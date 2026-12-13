use database_manager::types::{
    DBDatetime, DBUInt, DBVarChar, DbResult, Filter, QueryFilters, Row, Value,
};
use database_manager::{DatabaseController, Table, TableDerive};
use uuid::Uuid;

use crate::database::table::TableServices;
use crate::database::DBTools;
use crate::types::PlayerSession;
use database_manager::types::DbType;

pub enum ServiceTypeUuid {
    Backend(Uuid),
    Proxy(Uuid)
}

#[derive(TableDerive, Debug, Clone)]
#[table_name("t_player_sessions")]
pub struct TablePlayerSessions {
    #[primary_key]
    #[auto_increment]
    id: DBUInt, // session ID
    created_at: DBDatetime, // format -> YYYY-MM-DD HH:MM:SS

    #[nullable]
    updated_at: Option<DBDatetime>,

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

    pub async fn update_by_player_id<M: DatabaseController>(
        manager: &M,
        id: u64,
        service_uuid: &ServiceTypeUuid,
    ) -> DbResult<()> {
        manager
            .update(
                Self::table_name(),
                &QueryFilters::new().add(Filter::eq("player_id", Value::from(id))),
                &Row::from([
                    (
                        "updated_at".to_string(),
                        Value::DateTime(DBDatetime::get_now()),
                    ),
                    match service_uuid {
                        ServiceTypeUuid::Backend(uuid) => {
                            ("backend_service_uuid".to_string(), DBTools::uuid_to_value(uuid))
                        }
                        ServiceTypeUuid::Proxy(uuid) => {
                            ("proxy_service_uuid".to_string(), DBTools::uuid_to_value(uuid))
                        }
                    }
                ]),
            )
            .await?;
        Ok(())
    }

    pub async fn delete_by_player_id<M: DatabaseController>(manager: &M, id: u64) -> DbResult<()> {
        manager
            .delete(
                Self::table_name(),
                &QueryFilters::new().add(Filter::eq("player_id", Value::from(id))),
            )
            .await?;
        Ok(())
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

    pub async fn count_players_from_task<M: DatabaseController>(
        db: &M,
        task_name: &String,
    ) -> DbResult<u64> {
        let table_name = format!("{} ps", Self::table_name());
        let z1 = format!("{}.backend_service_uuid", TablePlayerSessions::table_name());
        let z11 = format!("{}.proxy_service_uuid", TableServices::table_name());
        let z2 = format!("{}.uuid", TableServices::table_name());
        let f = QueryFilters::new().add(Filter::eq(
            format!("{}.task", TableServices::table_name()),
            Value::from(task_name.to_string()),
        ));
        let mut rows = db
            .query_with_join(&table_name, vec![(TableServices::table_name(), z1, z2.clone())], &f)
            .await?;
        let rows1 = db.query_with_join(&table_name, vec![(TableServices::table_name(), z11, z2)], &f).await?;
        rows = [rows, rows1].concat();

        Ok(rows.len() as u64)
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
            value.backend_service_uuid.map(|s| Uuid::parse_str(s.value().as_ref()).unwrap()),
        )
    }
}
