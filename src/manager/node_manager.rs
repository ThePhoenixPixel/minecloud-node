use std::sync::Arc;

use crate::api::cluster::{ClusterClient, RestClusterClient};
use crate::config::CloudConfig;
use crate::log_warning;
use crate::manager::{ServiceManagerRef, TaskManagerRef};
use crate::types::{EntityId, Service, ServiceProcessRef, ServiceStatus, Task};
use crate::utils::error::*;

pub struct NodeManager {
    service_manager: ServiceManagerRef,
    task_manager: TaskManagerRef,
    _cluster: Box<dyn ClusterClient>,
    cloud_config: Arc<CloudConfig>,
}

#[derive(PartialEq)]
enum StartingType {
    Local,
    Cluster,
}

impl NodeManager {
    pub async fn new(
        cloud_config: Arc<CloudConfig>,
        service_manager: ServiceManagerRef,
        task_manager: TaskManagerRef,
    ) -> CloudResult<NodeManager> {
        Ok(NodeManager {
            service_manager,
            task_manager,
            _cluster: Box::new(RestClusterClient::new(cloud_config.clone())),
            cloud_config,
        })
    }

    pub async fn stop_all_local_services(&self, msg: &str) {
        let services = self
            .service_manager
            .read()
            .await
            .filter_services(|s| s.is_start())
            .await;
        for s in services {
            self.stop_service(s.get_id().await, msg).await;
        }
    }

    pub async fn stop_service(&self, id: EntityId, msg: &str) {
        let service_ref = { self.service_manager.read().await.find_from_id(&id) };

        if let Some(service_ref) = service_ref {
            // service is local
            {
                let sm = self.service_manager.read().await;
                sm.update_status(&service_ref, ServiceStatus::Stopping)
                    .await;
            }

            match self.unregistered_local_service(&service_ref).await {
                Ok(_) => (),
                Err(e) => log_warning!(3, "{:?}", e),
            };

            self.service_manager
                .write()
                .await
                .stop_service(&service_ref, msg)
                .await;
        } else {
            // service is remote
            log_warning!("Not impl! Send stop command to Other Node");
            return;
        }
    }
    pub async fn is_responsible_for_task(&self, task: &Task) -> bool {
        task.is_responsible_node(&self.cloud_config.get_name())
    }

    pub async fn get_all_services_from_task(&self, task_name: &str) -> Vec<Service> {
        let service_refs = self
            .service_manager
            .read()
            .await
            .filter_services(|s| s.get_name() == task_name)
            .await;
        let mut services = Vec::new();

        for service_ref in service_refs {
            services.push(service_ref.read().await.get_service().clone());
        }

        services
    }

    pub async fn start_service_from_task(&self, task: &Task) -> CloudResult<()> {
        if self.find_best_node(task).await == StartingType::Cluster {
            // send start request to Node
            return Ok(());
        }

        // start service local
        let service_ref = {
            let task_ref = {
                let tm = self.task_manager.read().await;
                tm.get_from_name(&task.get_name())?
            };

            let mut sm = self.service_manager.write().await;
            sm.get_or_create_service(&task_ref).await?
        };

        self.service_manager.read().await.start(service_ref).await?;
        Ok(())
    }

    pub async fn get_online_backend_server(&self) -> Vec<Service> {
        let services = self
            .service_manager
            .read()
            .await
            .filter_services(|s| s.is_running() && s.is_backend_server())
            .await;
        let mut result = Vec::new();
        for s in services {
            result.push(s.read().await.get_service().clone())
        }
        result
    }

    /// Local (Server Plugin called) -> info sent to Cluster
    pub async fn on_local_service_registered(&self, id: EntityId) -> CloudResult<()> {
        let service_ref = { self.service_manager.read().await.get_from_id(&id)? };

        {
            let sm = self.service_manager.read().await;
            sm.update_status(&service_ref, ServiceStatus::Running).await;
        }

        self.service_manager
            .read()
            .await
            .register_on_proxy(service_ref.read().await.get_service())
            .await?;

        Ok(())
    }

    async fn unregistered_local_service(&self, service_ref: &ServiceProcessRef) -> CloudResult<()> {
        self.service_manager
            .read()
            .await
            .unregister_from_proxy(service_ref.read().await.get_service())
            .await?;

        Ok(())
    }

    /// Remote (Node called) -> info Local
    pub async fn on_remote_service_registered(&self, service: Service) -> CloudResult<()> {
        self.service_manager
            .read()
            .await
            .register_on_proxy(&service)
            .await?;
        Ok(())
    }

    /// Local (Server Plugin called) -> info sent to Cluster
    pub async fn on_local_service_shutdown(&self, id: EntityId) -> CloudResult<()> {
        let service_ref = {
            let sm = self.service_manager.read().await;
            sm.get_from_id(&id)?
        };

        if service_ref.read().await.is_shutdown_init() {
            return Ok(());
        }

        self.unregistered_local_service(&service_ref).await?;

        Ok(())
    }

    /// Remote (Node called) -> info Local
    pub async fn on_remote_service_shutdown(&self, service: Service) -> CloudResult<()> {
        self.service_manager
            .read()
            .await
            .unregister_from_proxy(&service)
            .await?;
        Ok(())
    }

    pub fn get_service_manager(&self) -> ServiceManagerRef {
        self.service_manager.clone()
    }

    /// find the best Node in Cluster to Start the new Service from Task
    async fn find_best_node(&self, task: &Task) -> StartingType {
        if self.can_start_on_local(task).await {
            StartingType::Local
        } else {
            StartingType::Cluster
        }
    }

    /// Prüft ob auf dem lokalen Node, von dieser Task, ein Service gestartet werden kann.
    /// zb Max Ram würde über schritten werden vom Node?
    /// Nodes defeniert in der Task-Config
    async fn can_start_on_local(&self, task: &Task) -> bool {
        let sm = self.service_manager.read().await;
        let current_max_ram = sm.get_current_max_ram().await;

        (task.check_is_node_in_list(&self.cloud_config.get_name())) || (self.cloud_config.get_max_ram() >= current_max_ram + task.get_max_ram() as u64)
    }

}
