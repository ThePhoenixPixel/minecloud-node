use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::internal::PlayerActionMessage;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Player {
    #[serde(rename = "id")]
    id: u64,

    #[serde(rename = "name")]
    name: String,

    #[serde(rename = "uuid")]
    uuid: Uuid,

    #[serde(rename = "session")]
    session: Option<PlayerSession>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct PlayerSession {
    id: u64,
    proxy_service_uuid: Uuid,
    backend_service_uuid: Option<Uuid>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct PlayerRequest {
    uuid: Uuid,
    name: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub enum PlayerAction {
    #[default]
    #[serde(rename = "join")]
    Join,

    #[serde(rename = "leave")]
    Leave,

    #[serde(rename = "switch_server")]
    SwitchServer,
}

impl PartialEq<PlayerAction> for &PlayerAction {
    fn eq(&self, other: &PlayerAction) -> bool {
        **self == *other
    }
}

impl Player {
    pub fn new(id: u64, name: String, uuid: Uuid, session: Option<PlayerSession>) -> Player {
        Player {
            id,
            name,
            uuid,
            session,
        }
    }

    pub fn get_id(&self) -> u64 {
        self.id
    }

    pub fn get_uuid(&self) -> Uuid {
        self.uuid
    }

    pub fn get_uuid_str(&self) -> String {
        self.uuid.to_string()
    }

    pub fn get_name(&self) -> &str {
        &self.name
    }

    pub fn get_session(&self) -> &Option<PlayerSession> {
        &self.session
    }

    pub fn set_session(&mut self, session: PlayerSession) {
        self.session = Some(session);
    }

    pub fn clear_session(&mut self) {
        self.session = None;
    }
}

impl PlayerSession {
    pub fn new(id: u64, proxy_service_uuid: Uuid, backend_service_uuid: Option<Uuid>) -> PlayerSession {
        PlayerSession { id, proxy_service_uuid, backend_service_uuid }
    }
    pub fn get_id(&self) -> u64 {
        self.id
    }

    pub fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    pub fn get_proxy_service_uuid(&self) -> &Uuid {
        &self.proxy_service_uuid
    }

    pub fn set_proxy_service_id(&mut self, uuid: Uuid) {
        self.proxy_service_uuid = uuid;
    }
}

impl PlayerRequest {
    pub fn get_uuid(&self) -> Uuid {
        self.uuid
    }
    pub fn get_name(&self) -> &String {
        &self.name
    }
}

impl From<&PlayerActionMessage> for Player {
    fn from(value: &PlayerActionMessage) -> Self {
        Player::new(
            0,
            value.get_player_name().to_string(),
            value.get_player_uuid(),
            None,
        )
    }
}

impl PlayerAction {
    pub fn to_string(&self) -> String {
        match self {
            PlayerAction::Join => String::from("Join"),
            PlayerAction::Leave => String::from("Leave"),
            PlayerAction::SwitchServer => String::from("SwitchServer"),
        }
    }
}
