use async_trait::async_trait;
use std::sync::{Arc, RwLock};

use crate::api::cluster::cluster_client::ClusterClient;
use crate::config::CloudConfig;
use crate::types::Node;
use crate::utils::error::CloudResult;

pub struct RestClusterClient {
    _nodes: RwLock<Vec<Node>>,
    cloud_config: Arc<CloudConfig>,
}

impl RestClusterClient {
    pub fn new(cloud_config: Arc<CloudConfig>) -> RestClusterClient {
        RestClusterClient {
            _nodes: RwLock::new(Vec::new()),
            cloud_config,
        }
    }
}

#[async_trait]
impl ClusterClient for RestClusterClient {
    async fn join_cluster(&self) -> CloudResult<()> {
        todo!()
    }
}
