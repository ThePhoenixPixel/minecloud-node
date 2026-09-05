use crate::types::NodeState;
use bx::network::address::Address;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
pub struct Node {
    name: String,
    uuid: Uuid,
    host: Address,
    state: NodeState
}

impl Node {
    fn new() {
        print!("noide etst");
    }
}
