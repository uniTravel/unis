//! # **unis** 订阅者

mod aggregator;

pub use aggregator::Aggregator;

use ahash::{AHashMap, AHashSet};
use opentelemetry::Context;
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
    util::AlignedVec,
};
use tokio::sync::OwnedSemaphorePermit;
use uuid::Uuid;

use crate::{
    UniResponse, app,
    diagnose::UniError,
    domain::{Aggregate, CommandEnum, EventEnum},
};

/// 流写入特征
pub trait Stream: Send + Sync + 'static {
    /// 从存储恢复聚合操作记录
    fn restore(
        &self,
        name: &'static str,
        latest: i64,
    ) -> impl Future<
        Output = Result<AHashMap<Uuid, (Vec<(u64, Vec<u8>)>, AHashSet<[u8; 16]>)>, UniError>,
    > + Send;
    /// 通知预热完成
    fn warmed(&self, name: &'static str) -> impl Future<Output = ()> + Send;
    /// 事件写入流
    fn write(
        &self,
        name: &'static str,
        agg_id: Uuid,
        com_id: [u8; 16],
        span_id: [u8; 8],
        revision: u64,
        bytes: AlignedVec,
        permit: OwnedSemaphorePermit,
    ) -> impl Future<Output = bool> + Send;
    /// 错误反馈写入流
    fn respond(
        &self,
        name: &'static str,
        agg_id: Uuid,
        com_id: [u8; 16],
        span_id: [u8; 8],
        res: UniResponse,
        permit: OwnedSemaphorePermit,
    ) -> impl Future<Output = ()> + Send;
}

/// 订阅者特征
pub trait Subscriber<A, C, E>: 'static
where
    A: Aggregate + app::Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    #[doc(hidden)]
    fn launch(app: &'static app::App) -> impl Future<Output = ()> + Send;
}

/// 命令消息结构
pub struct Com<C>
where
    C: CommandEnum,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
{
    /// 聚合 Id
    pub agg_id: Uuid,
    /// 聚合命令 Id
    pub com_id: [u8; 16],
    /// 追踪跨度 Id
    pub span_id: [u8; 8],
    /// 追踪上下文
    pub cx: Context,
    /// 命令数据
    pub com: C,
}
