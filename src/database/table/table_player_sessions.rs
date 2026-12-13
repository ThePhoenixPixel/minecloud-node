use database_manager::types::{
    DBDatetime, DBUInt, DBVarChar, DbResult, Filter, QueryFilters, Row, Value,
};
use database_manager::{DatabaseController, Table, TableDerive};
use uuid::Uuid;

use crate::database::DBTools;
use crate::types::PlayerSession;

/// Eine Session pro Spieler.
///
/// * `proxy_service_uuid`   – Proxy, auf dem der Spieler online ist (gesetzt beim Proxy-Join)
/// * `backend_service_uuid` – Backend-Server, auf dem er gerade ist (NULL solange er auf keinem ist)
///
/// Die Spielerzahl eines Services ist die Anzahl der Sessions, die auf ihn zeigen.
#[derive(TableDerive, Debug, Clone)]
#[table_name("t_player_sessions")]
pub struct TablePlayerSessions {
    #[primary_key]
    #[auto_increment]
    id: DBUInt, // session ID
    created_at: DBDatetime, // format -> YYYY-MM-DD HH:MM:SS

    #[nullable]
    updated_at: Option<DBDatetime>,

    #[unique]
    player_id: DBUInt,

    proxy_service_uuid: DBVarChar,

    #[nullable]
    backend_service_uuid: Option<DBVarChar>,
}

impl TablePlayerSessions {
    pub fn new(player_id: u64, proxy_service_uuid: &Uuid) -> Self {
        TablePlayerSessions {
            id: DBUInt::default(),
            created_at: DBDatetime::get_now(),
            updated_at: None,
            player_id: DBUInt::from(player_id),
            proxy_service_uuid: DBTools::uuid_to_varchar(proxy_service_uuid),
            backend_service_uuid: None,
        }
    }

    pub async fn create<M: DatabaseController>(&self, manager: &M) -> DbResult<()> {
        self.insert(manager).await?;
        Ok(())
    }

    /// Setzt den Backend-Server der Session (Join auf einem Backend oder Serverwechsel).
    pub async fn set_backend_by_player_id<M: DatabaseController>(
        manager: &M,
        player_id: u64,
        backend_service_uuid: &Uuid,
    ) -> DbResult<usize> {
        manager
            .update(
                Self::table_name(),
                &QueryFilters::new().add(Filter::eq("player_id", Value::from(player_id))),
                &Row::from([
                    (
                        "updated_at".to_string(),
                        Value::DateTime(DBDatetime::get_now()),
                    ),
                    (
                        "backend_service_uuid".to_string(),
                        DBTools::uuid_to_value(backend_service_uuid),
                    ),
                ]),
            )
            .await
    }

    /// Leert den Backend-Server der Session, aber nur wenn der Spieler noch auf genau diesem
    /// Backend steht. Bei einem Serverwechsel kann das Leave vom alten Server nach dem Join
    /// auf dem neuen ankommen, dann darf der neue Eintrag nicht gelöscht werden.
    pub async fn clear_backend_by_player_id<M: DatabaseController>(
        manager: &M,
        player_id: u64,
        backend_service_uuid: &Uuid,
    ) -> DbResult<usize> {
        let filters = QueryFilters::new()
            .add(Filter::eq("player_id", Value::from(player_id)))
            .add(Filter::eq(
                "backend_service_uuid",
                DBTools::uuid_to_value(backend_service_uuid),
            ));
        Self::clear_backend(manager, &filters).await
    }

    /// Leert bei allen Sessions den Backend-Server (Backend wurde gestoppt).
    pub async fn clear_backend_by_service<M: DatabaseController>(
        manager: &M,
        backend_service_uuid: &Uuid,
    ) -> DbResult<usize> {
        let filters = QueryFilters::new().add(Filter::eq(
            "backend_service_uuid",
            DBTools::uuid_to_value(backend_service_uuid),
        ));
        Self::clear_backend(manager, &filters).await
    }

    async fn clear_backend<M: DatabaseController>(
        manager: &M,
        filters: &QueryFilters,
    ) -> DbResult<usize> {
        manager
            .update(
                Self::table_name(),
                filters,
                &Row::from([
                    (
                        "updated_at".to_string(),
                        Value::DateTime(DBDatetime::get_now()),
                    ),
                    ("backend_service_uuid".to_string(), Value::Null),
                ]),
            )
            .await
    }

    pub async fn delete_by_player_id<M: DatabaseController>(manager: &M, id: u64) -> DbResult<usize> {
        manager
            .delete(
                Self::table_name(),
                &QueryFilters::new().add(Filter::eq("player_id", Value::from(id))),
            )
            .await
    }

    /// Löscht alle Sessions eines Proxys (Proxy wurde gestoppt oder startet neu).
    pub async fn delete_by_proxy<M: DatabaseController>(
        manager: &M,
        proxy_service_uuid: &Uuid,
    ) -> DbResult<usize> {
        manager
            .delete(
                Self::table_name(),
                &QueryFilters::new().add(Filter::eq(
                    "proxy_service_uuid",
                    DBTools::uuid_to_value(proxy_service_uuid),
                )),
            )
            .await
    }

    pub async fn find_by_player_id<M: DatabaseController>(
        db: &M,
        id: u64,
    ) -> DbResult<Option<TablePlayerSessions>> {
        let mut filter = QueryFilters::new();
        filter.add_filter(Filter::eq("player_id", Value::from(id)));

        let row = db
            .query_one(TablePlayerSessions::table_name(), &filter)
            .await?;

        if let Some(row) = row {
            Ok(Some(Self::from_row(&row)?))
        } else {
            Ok(None)
        }
    }

    /// Anzahl der Spieler auf einem Proxy
    pub async fn count_by_proxy<M: DatabaseController>(
        db: &M,
        proxy_service_uuid: &Uuid,
    ) -> DbResult<u64> {
        let filters = QueryFilters::new().add(Filter::eq(
            "proxy_service_uuid",
            DBTools::uuid_to_value(proxy_service_uuid),
        ));
        Ok(db.count(Self::table_name(), &filters).await? as u64)
    }

    /// Anzahl der Spieler auf einem Backend-Server
    pub async fn count_by_backend<M: DatabaseController>(
        db: &M,
        backend_service_uuid: &Uuid,
    ) -> DbResult<u64> {
        let filters = QueryFilters::new().add(Filter::eq(
            "backend_service_uuid",
            DBTools::uuid_to_value(backend_service_uuid),
        ));
        Ok(db.count(Self::table_name(), &filters).await? as u64)
    }

    pub fn get_id(&self) -> u64 {
        self.id.0
    }
}

impl From<TablePlayerSessions> for PlayerSession {
    fn from(value: TablePlayerSessions) -> Self {
        PlayerSession::new(
            value.get_id(),
            Uuid::parse_str(value.proxy_service_uuid.value().as_ref()).unwrap(),
            value
                .backend_service_uuid
                .as_ref()
                .and_then(|v| Uuid::parse_str(v.value().as_ref()).ok()),
        )
    }
}
