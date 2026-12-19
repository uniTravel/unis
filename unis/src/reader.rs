//! # **unis** 聚合读模型

pub(crate) mod postgres;
pub(crate) mod valkey;

use ahash::AHashMap;
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
    util::AlignedVec,
};
use sqlx::types::Json;
use std::marker::PhantomData;
use uuid::Uuid;

use crate::{diagnose::UniError, domain::Aggregate};

/// 聚合读模型缓存特征
pub trait Cache: Sized + 'static {
    /// 从缓存读取聚合
    fn get(agg_id: Uuid) -> impl Future<Output = Option<Vec<u8>>>;
    /// 聚合插入缓存
    fn insert(aggs: AHashMap<Uuid, AlignedVec>) -> impl Future<Output = Result<(), String>>;
}

/// 聚合读模型存储特征
pub trait Store: Sized + 'static
where
    <<Self as Store>::A as Archive>::Archived:
        Deserialize<<Self as Store>::A, Strategy<Pool, Error>>,
{
    /// 聚合类型
    type A: Aggregate;

    /// 从存储读取聚合
    fn read(agg_id: Uuid) -> impl Future<Output = Option<Self::A>>;
    /// 聚合写入存储
    fn write(aggs: AHashMap<Uuid, Json<Self::A>>) -> impl Future<Output = Result<(), String>>;
}

pub(crate) struct Reader<A, C = valkey::Valkey, S = postgres::Postgres<A>>
where
    A: Aggregate,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: Cache,
    S: Store<A = A>,
{
    _marker: PhantomData<(A, C, S)>,
}

impl<A, C, S> Reader<A, C, S>
where
    A: Aggregate,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: Cache,
    S: Store<A = A>,
{
    pub async fn load(agg_id: Uuid) -> Result<A, UniError> {
        match C::get(agg_id).await {
            Some(bytes) => Ok(A::from_bytes(&bytes)?),
            None => match S::read(agg_id).await {
                Some(agg) => Ok(agg),
                None => Err(UniError::CacheError),
            },
        }
    }
}
