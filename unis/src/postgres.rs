//! # **unis** 缓存管理
//!
//!

use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
};
use sqlx::PgPool;
use std::sync::OnceLock;
use uuid::Uuid;

use crate::domain::Aggregate;

pub(crate) static PG: OnceLock<PgPool> = OnceLock::new();

pub(crate) async fn load<A>(_agg_id: Uuid) -> Result<A, String>
where
    A: Aggregate,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
{
    // TODO：从 Postgres 加载数据
    todo!()
}
