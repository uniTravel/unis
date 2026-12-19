use redis::aio::ConnectionManager;
use std::sync::OnceLock;
use tracing::{error, warn};

use crate::{config::valkey, reader::Cache};

static CONN: OnceLock<ConnectionManager> = OnceLock::new();
pub async fn init() -> redis::RedisResult<()> {
    let client = redis::Client::open(valkey::url())?;
    let mgr = client.get_connection_manager().await?;
    let _ = CONN.set(mgr);
    Ok(())
}
fn conn() -> ConnectionManager {
    CONN.get()
        .expect("valkey ConnectionManager 未初始化")
        .clone()
}

pub struct Valkey;

impl Cache for Valkey {
    async fn get(agg_id: uuid::Uuid) -> Option<Vec<u8>> {
        match redis::cmd("GET")
            .arg(agg_id)
            .query_async::<Option<Vec<u8>>>(&mut conn())
            .await
        {
            Ok(Some(bytes)) => Some(bytes),
            Ok(None) => {
                warn!(%agg_id, warn = "键不存在", "读取聚合读模型缓存失败");
                None
            }
            Err(e) => {
                // Err(format!("Valkey 服务端错误 {e}")),
                error!(%agg_id, error = ?e, "读取聚合读模型存储失败");
                None
            }
        }
    }

    async fn insert(
        _aggs: ahash::AHashMap<uuid::Uuid, rkyv::util::AlignedVec>,
    ) -> Result<(), String> {
        todo!()
    }
}
