//! # **unis** 产品聚合规范名称
//!
//!

use ahash::RandomState;
use dashmap::DashMap;
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
};
use std::{
    any::TypeId,
    sync::{LazyLock, OnceLock},
};

use crate::domain::Aggregate;

/// 产品聚合名称特征
pub trait Name: 'static {
    /// 产品聚合名称
    fn name() -> &'static str;
    /// 产品聚合命令名称
    fn name_com() -> &'static str;
}

pub(crate) static NAME: OnceLock<String> = OnceLock::new();

impl<A> Name for A
where
    A: Aggregate + 'static,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
{
    fn name() -> &'static str {
        static CACHE: LazyLock<DashMap<TypeId, &'static str, RandomState>> =
            LazyLock::new(|| DashMap::with_hasher(RandomState::new()));
        let type_id = TypeId::of::<A>();

        if let Some(entry) = CACHE.get(&type_id) {
            return &entry;
        }

        &CACHE.entry(type_id).or_insert_with(|| {
            let agg_type = A::type_name();
            let prod = NAME.get().expect("产品名称未赋值");
            let name = format!("{}.{}", prod, agg_type);
            Box::leak(Box::new(name))
        })
    }

    fn name_com() -> &'static str {
        static CACHE: LazyLock<DashMap<TypeId, &'static str, RandomState>> =
            LazyLock::new(|| DashMap::with_hasher(RandomState::new()));
        let type_id = TypeId::of::<A>();

        if let Some(entry) = CACHE.get(&type_id) {
            return &entry;
        }

        &CACHE.entry(type_id).or_insert_with(|| {
            let topic_com = format!("{}-command", Self::name());
            Box::leak(Box::new(topic_com))
        })
    }
}
