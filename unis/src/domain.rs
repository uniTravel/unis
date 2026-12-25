//! # **unis** 领域特征

use rkyv::{
    Archive, Deserialize, Serialize,
    api::high::{to_bytes_in_with_alloc, to_bytes_with_alloc},
    de::Pool,
    rancor::{Error, Strategy},
    ser::{
        Serializer,
        allocator::{Arena, ArenaHandle},
        sharing::Share,
    },
    util::AlignedVec,
};
use std::future::Future;
use uuid::Uuid;

use crate::diagnose::{CheckError, UniError};

/// 聚合特征
pub trait Aggregate:
    Archive
    + Sized
    + Clone
    + Sync
    + Send
    + for<'m> Serialize<Strategy<Serializer<AlignedVec, ArenaHandle<'m>, Share>, Error>>
    + 'static
where
    <Self as Archive>::Archived: Deserialize<Self, Strategy<Pool, Error>>,
{
    /// 构造函数
    fn new(id: Uuid) -> Self;
    /// 修订聚合版本
    fn next(&mut self);
    /// 获取 id
    fn id(&self) -> Uuid;
    /// 获取 revision
    fn revision(&self) -> u64;
    /// 获取聚合类型全称
    fn type_name() -> &'static str;

    /// 序列化
    #[inline(always)]
    fn to_bytes(&self, arena: &mut Arena) -> Result<AlignedVec, UniError> {
        Ok(to_bytes_with_alloc(self, arena.acquire())?)
    }

    /// 反序列化
    #[inline(always)]
    fn from_bytes(bytes: &[u8]) -> Result<Self, UniError> {
        let required_align = std::mem::align_of::<Self::Archived>();
        if bytes.as_ptr().align_offset(required_align) == 0 {
            Ok(unsafe { rkyv::from_bytes_unchecked::<Self, Error>(bytes) }?)
        } else {
            let mut aligned = AlignedVec::<16>::with_capacity(bytes.len());
            aligned.extend_from_slice(bytes);
            Ok(unsafe { rkyv::from_bytes_unchecked::<Self, Error>(&aligned) }?)
        }
    }
}

/// 事件特征
pub trait Event:
    Archive
    + Sized
    + for<'m> Serialize<Strategy<Serializer<Vec<u8>, ArenaHandle<'m>, Share>, Error>>
    + 'static
where
    <<Self as Event>::A as Archive>::Archived:
        Deserialize<<Self as Event>::A, Strategy<Pool, Error>>,
{
    /// 聚合类型
    type A: Aggregate;

    /// 事件应用到聚合
    fn apply(&self, agg: &mut Self::A);

    /// 处理事件
    #[inline]
    fn process(&self, agg: &mut Self::A) {
        self.apply(agg);
        agg.next();
    }
}

/// 命令特征
pub trait Command:
    Archive
    + Sized
    + Clone
    + for<'m> Serialize<Strategy<Serializer<Vec<u8>, ArenaHandle<'m>, Share>, Error>>
    + 'static
where
    <<Self as Command>::A as Archive>::Archived:
        Deserialize<<Self as Command>::A, Strategy<Pool, Error>>,
{
    /// 聚合类型
    type A: Aggregate;
    /// 事件类型
    type E: Event<A = Self::A>;

    /// 检查命令是否合法
    fn check(&self, agg: &Self::A) -> Result<(), CheckError>;
    /// 执行命令，生成相应事件
    fn apply(self, agg: &Self::A) -> Self::E;

    /// 处理命令
    #[inline]
    fn process(self, na: &mut Self::A) -> Result<Self::E, CheckError> {
        self.check(&na)?;
        let evt = self.apply(&na);
        evt.process(na);
        Ok(evt)
    }

    /// 序列化
    #[inline(always)]
    fn to_bytes_in(&self, arena: &mut Arena) -> Result<Vec<u8>, Error> {
        Ok(to_bytes_in_with_alloc(self, Vec::new(), arena.acquire())?)
    }
}

/// 事件枚举特征
pub trait EventEnum:
    Send
    + Archive
    + Sized
    + for<'m> Serialize<Strategy<Serializer<AlignedVec, ArenaHandle<'m>, Share>, Error>>
    + 'static
where
    <Self as Archive>::Archived: Deserialize<Self, Strategy<Pool, Error>>,
    <<Self as EventEnum>::A as Archive>::Archived:
        Deserialize<<Self as EventEnum>::A, Strategy<Pool, Error>>,
{
    /// 聚合类型
    type A: Aggregate;

    /// 重播事件到聚合
    fn replay(&self, agg: &mut Self::A);

    /// 序列化
    #[inline(always)]
    fn to_bytes(&self, arena: &mut Arena) -> Result<AlignedVec, UniError> {
        Ok(to_bytes_with_alloc(self, arena.acquire())?)
    }

    /// 反序列化
    #[inline(always)]
    fn from_bytes(bytes: &[u8]) -> Result<Self, UniError> {
        let required_align = std::mem::align_of::<Self::Archived>();
        if bytes.as_ptr().align_offset(required_align) == 0 {
            Ok(unsafe { rkyv::from_bytes_unchecked::<Self, Error>(bytes) }?)
        } else {
            let mut aligned = AlignedVec::<16>::with_capacity(bytes.len());
            aligned.extend_from_slice(bytes);
            Ok(unsafe { rkyv::from_bytes_unchecked::<Self, Error>(&aligned) }?)
        }
    }
}

/// 命令枚举特征
pub trait CommandEnum:
    Send
    + Archive
    + Sized
    + Sync
    + Clone
    + for<'m> Serialize<Strategy<Serializer<AlignedVec, ArenaHandle<'m>, Share>, Error>>
    + 'static
where
    <Self as Archive>::Archived: Deserialize<Self, Strategy<Pool, Error>>,
    <<Self as CommandEnum>::A as Archive>::Archived:
        Deserialize<<Self as CommandEnum>::A, Strategy<Pool, Error>>,
    <<Self as CommandEnum>::E as Archive>::Archived:
        Deserialize<<Self as CommandEnum>::E, Strategy<Pool, Error>>,
{
    /// 聚合类型
    type A: Aggregate;
    /// 事件枚举类型
    type E: EventEnum<A = Self::A>;

    /// 执行命令枚举
    fn apply(self, agg: &mut Self::A) -> impl Future<Output = Result<Self::E, CheckError>> + Send;
    /// 判断是否创建聚合的命令
    fn ctor(&self) -> bool;

    /// 序列化
    #[inline(always)]
    fn to_bytes(&self, arena: &mut Arena) -> Result<AlignedVec, UniError> {
        Ok(to_bytes_with_alloc(self, arena.acquire())?)
    }

    /// 反序列化
    #[inline(always)]
    fn from_bytes(bytes: &[u8]) -> Result<Self, UniError> {
        let required_align = std::mem::align_of::<Self::Archived>();
        if bytes.as_ptr().align_offset(required_align) == 0 {
            Ok(unsafe { rkyv::from_bytes_unchecked::<Self, Error>(bytes) }?)
        } else {
            let mut aligned = AlignedVec::<16>::with_capacity(bytes.len());
            aligned.extend_from_slice(bytes);
            Ok(unsafe { rkyv::from_bytes_unchecked::<Self, Error>(&aligned) }?)
        }
    }
}
