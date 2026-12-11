//! # **unis** 缓存管理
//!
//!

use redis::Client;
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
};
use std::{marker::PhantomData, sync::OnceLock};
use uuid::Uuid;

use crate::{
    domain::{Aggregate, EventEnum},
    name::Name,
};

pub(crate) static CLIENT: OnceLock<Client> = OnceLock::new();

pub(crate) async fn load<A>(_agg_id: Uuid) -> Result<A, String>
where
    A: Aggregate,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
{
    // TODO：从 Redis 加载数据
    todo!()
}

/// Redis 缓存结构
pub struct Redis<A, E>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    _marker: PhantomData<E>,
}

