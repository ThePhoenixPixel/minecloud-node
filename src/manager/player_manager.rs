use database_manager::DatabaseManager;
use std::sync::Arc;
use tokio::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use uuid::Uuid;

use crate::api::internal::{
    OutgoingMessage, OutgoingMessageType, PlayerActionMessage, ServiceInfoResponse,
};
use crate::database::table::{TablePlayerEvents, TablePlayerSessions, TablePlayers};
use crate::manager::{ServiceManagerRef, TaskManagerRef};
use crate::types::{Player, PlayerAction, PlayerSession, ServicePlayerStatus, ServiceProcessRef};
use crate::utils::error::*;
use crate::utils::utils::Utils;
use crate::{error, log_info, log_warning};

pub struct PlayerManager {
    db: Arc<DatabaseManager>,
    service_manager: ServiceManagerRef,
    task_manager: TaskManagerRef,

    //players: HashMap<u64, Player>,
}

pub struct PlayerManagerRef(Arc<RwLock<PlayerManager>>);

impl PlayerManager {
    pub fn new(
        db: Arc<DatabaseManager>,
        service_manager: ServiceManagerRef,
        task_manager: TaskManagerRef,
    ) -> PlayerManager {
        PlayerManager {
            db,
            service_manager,
            task_manager,

            //players: HashMap::new(),
        }
    }

    pub async fn handle_action(&self, req: PlayerActionMessage) -> CloudResult<OutgoingMessage> {
        let mut out_msg: OutgoingMessage = OutgoingMessage::null(None);

        let service_ref = {
            let sm = self.service_manager.read().await;
            sm.get_from_id(&req.get_service_uuid())?
        };

        let p = Player::from(&req);
        let mut player = self.get_or_create_player(&p).await?;

        let task_ref = {
            let s = service_ref.read().await;
            self.task_manager
                .get_task_ref_from_name(s.get_service().get_task_name())
                .await?
        };
        let id = service_ref.get_id().await;
        let is_proxy = service_ref.is_proxy().await;

        if req.get_action() == PlayerAction::Join {
            if is_proxy {
                out_msg = self.on_proxy_join(&mut player, &service_ref, &id).await?;
            } else {
                self.on_backend_join(&mut player, &service_ref, &id).await?;
            }
        } else if req.get_action() == PlayerAction::Leave {
            // todo: beim leaver eine zeit setezn der nächste der delteing würde gucjt nacj zeit ja dann delte wenn nicht zeit setzene ...
            self.on_leave(&mut player, &service_ref, &id, is_proxy)
                .await?;
        }
        // Spielerzahl wird anhand der Sessions neu ermittelt.
        // Dadurch können doppelte oder fehlende Join-/Leave-Events die Spielerzahl nicht dauerhaft verfälschen.
        let current_players = self.count_players(&id, is_proxy).await?;

        {
            let mut service = service_ref.write().await;
            service.set_current_player(current_players);
        }

        let service_player_status = {
            let sm = self.service_manager.read().await;

            match sm.get_service_player_status(&service_ref).await {
                Ok(status) => status,
                Err(e) => {
                    log_warning!(
                        "Can't get ServicePlayerStatus from Service: {}, Error: {}",
                        service_ref.read().await.get_name(),
                        e
                    );

                    ServicePlayerStatus::Full(100)
                }
            }
        };

        match service_player_status {
            ServicePlayerStatus::Empty(_) => {
                service_ref.write().await.start_idle_timer();
            }
            ServicePlayerStatus::Optimal(_) => {
                service_ref.write().await.clear_idle_timer();
            }
            ServicePlayerStatus::Full(_) => {}
        }

        Ok(out_msg)
    }

    async fn register_player(&self, player: &Player) -> CloudResult<Player> {
        let db_player = TablePlayers::new(&player.get_uuid(), &player.get_name())?;
        db_player.create(self.get_db()).await?;
        log_info!(
            7,
            "[DB t_players] Register new Player: [{}] [{}]",
            player.get_name(),
            player.get_uuid_str()
        );
        self.get_player_by_uuid(&player.get_uuid())
            .await?
            .ok_or_else(|| error!(CantRegisterPlayer))
    }

    async fn get_or_create_player(&self, player: &Player) -> CloudResult<Player> {
        if let Some(mut existing) = self.get_player_by_uuid(&player.get_uuid()).await? {
            self.set_session_for_player(&mut existing).await?;
            return Ok(existing);
        }
        let mut player = self.register_player(player).await?;
        self.set_session_for_player(&mut player).await?;
        Ok(player)
    }

    async fn update_last_seen(&self, player: &Player) -> CloudResult<()> {
        TablePlayers::update_last_seen(self.get_db(), player.get_id()).await?;
        log_info!(
            8,
            "[DB t_players] Update 'last_seen' for Player: [{}]",
            player.get_name()
        );
        Ok(())
    }

    async fn update_last_login(&self, player: &Player) -> CloudResult<()> {
        TablePlayers::update_last_login(self.get_db(), player.get_id()).await?;
        log_info!(
            8,
            "[DB t_players] Update 'last_login' for Player: [{}]",
            player.get_name()
        );
        Ok(())
    }

    async fn get_player_by_uuid(&self, uuid: &Uuid) -> CloudResult<Option<Player>> {
        Ok(TablePlayers::find_by_uuid(self.get_db(), uuid)
            .await?
            .map(Player::from))
    }

    pub async fn find_player_by_name(&self, name: &str) -> CloudResult<Option<Player>> {
        Ok(TablePlayers::find_by_name(self.get_db(), name)
            .await?
            .map(Player::from))
    }


    async fn create_session(&self, player: &mut Player, service_uuid: &Uuid) -> CloudResult<()> {
        let _ = TablePlayerSessions::delete_by_player_id(self.get_db(), player.get_id()).await;
        let session = TablePlayerSessions::new(player.get_id(), service_uuid);
        session.create(self.get_db()).await?;
        self.set_session_for_player(player).await?;
        log_info!(
            7,
            "[DB t_player_sessions] Create Player Session. Player: [{}]",
            player.get_name()
        );
        Ok(())
    }

    async fn on_proxy_join(
        &self,
        player: &mut Player,
        service_ref: &ServiceProcessRef,
        proxy_id: &Uuid,
    ) -> CloudResult<OutgoingMessage> {
        // Hat der Spieler schon eine Session auf diesem Proxy, ist das ein doppelter Join
        // (z.B. vom Plugin gesendet). Dann kein neues Event, keine neue Session.
        let duplicate = matches!(
            player.get_session(),
            Some(session) if session.get_proxy_service_uuid() == proxy_id
        );

        if duplicate {
            log_warning!(
                "[Join] Player |{}| has already a session on proxy |{}|, duplicate join ignored",
                player.get_name(),
                proxy_id
            );
        } else {
            self.add_event(player, service_ref, &PlayerAction::Join, None)
                .await?;
        }

        let out_msg = self.default_connect_response().await;

        if !duplicate {
            self.create_session(player, proxy_id).await?;
            self.update_last_login(player).await?;
        }
        Ok(out_msg)
    }

    async fn on_backend_join(
        &self,
        player: &mut Player,
        service_ref: &ServiceProcessRef,
        backend_id: &Uuid,
    ) -> CloudResult<()> {
        self.add_event(player, service_ref, &PlayerAction::Join, None)
            .await?;

        if player.get_session().is_none() {
            log_warning!(
                "[Join] Player |{}| joined backend |{}| without a proxy session",
                player.get_name(),
                backend_id
            );
            return Ok(());
        }

        TablePlayerSessions::set_backend_by_player_id(self.get_db(), player.get_id(), backend_id)
            .await?;
        self.set_session_for_player(player).await?;
        Ok(())
    }

    async fn on_leave(
        &self,
        player: &mut Player,
        service_ref: &ServiceProcessRef,
        service_id: &Uuid,
        is_proxy: bool,
    ) -> CloudResult<()> {
        let session_id = player.get_session().clone().map(|s| s.get_id());
        self.add_event(player, service_ref, &PlayerAction::Leave, session_id)
            .await?;

        if is_proxy {
            let player_id = player.get_id();
            match self.delete_session(player).await {
                Ok(_) => log_info!(7, "Session for Player |{}| deleted", player_id),
                Err(e) => log_warning!("Cant delete Session for Player |{}|: {}", player_id, e),
            }
        } else {
            // Nur leeren, wenn der Spieler noch auf diesem Backend steht (Serverwechsel)
            TablePlayerSessions::clear_backend_by_player_id(
                self.get_db(),
                player.get_id(),
                service_id,
            )
                .await?;
            self.set_session_for_player(player).await?;
        }
        Ok(())
    }

    /// Antwort an den Proxy beim Join: der Server, auf den der Spieler verbunden wird
    async fn default_connect_response(&self) -> OutgoingMessage {
        let service_manager = self.service_manager.read().await;
        match service_manager.find_next_default_connect_server().await {
            Some(s) => {
                match Utils::convert_to_json(&ServiceInfoResponse::new(s.read().await.get_service()))
                {
                    Some(data) => OutgoingMessage::ok(None, OutgoingMessageType::Response, data),
                    None => OutgoingMessage::err(None, "Cant parse the ServerInfo".to_string()),
                }
            }
            None => OutgoingMessage::err(None, "Cant find a Default Server".to_string()),
        }
    }

    async fn count_players(&self, service_id: &Uuid, is_proxy: bool) -> CloudResult<u32> {
        let count = if is_proxy {
            TablePlayerSessions::count_by_proxy(self.get_db(), service_id).await?
        } else {
            TablePlayerSessions::count_by_backend(self.get_db(), service_id).await?
        };
        Ok(count as u32)
    }

    async fn delete_session(&self, player: &mut Player) -> CloudResult<()> {
        TablePlayerSessions::delete_by_player_id(self.get_db(), player.get_id()).await?;
        player.clear_session();
        Ok(())
    }

    async fn set_session_for_player(&self, player: &mut Player) -> CloudResult<()> {
        if let Some(s) =
            TablePlayerSessions::find_by_player_id(self.get_db(), player.get_id()).await?
        {
            player.set_session(PlayerSession::from(s));
        }
        Ok(())
    }

    /// session_id_override: beim Leave wird die Session-ID vor dem Löschen gesichert
    /// und hier explizit übergeben damit das Event die richtige ID bekommt
    pub async fn add_event(
        &self,
        player: &Player,
        service: &ServiceProcessRef,
        event_type: &PlayerAction,
        session_id_override: Option<u64>,
    ) -> CloudResult<()> {
        let event = TablePlayerEvents::new_with_session(
            player,
            service,
            event_type.to_string(),
            session_id_override.or_else(|| player.get_session().clone().map(|s| s.get_id())),
        )
            .await;
        event.create(self.get_db()).await?;
        Ok(())
    }

    fn get_db(&self) -> &DatabaseManager {
        self.db.as_ref()
    }
}

impl PlayerManagerRef {
    pub async fn new(
        db: Arc<DatabaseManager>,
        service_manager: ServiceManagerRef,
        task_manager: TaskManagerRef,
    ) -> PlayerManagerRef {
        PlayerManagerRef(Arc::new(RwLock::new(PlayerManager::new(db, service_manager, task_manager))))
    }

    pub async fn read(&self) -> RwLockReadGuard<'_, PlayerManager> {
        self.0.read().await
    }
    pub async fn write(&self) -> RwLockWriteGuard<'_, PlayerManager> {
        self.0.write().await
    }

}

impl Clone for PlayerManagerRef {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}