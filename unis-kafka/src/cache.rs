//! # Kafka 缓存处理

use ahash::{AHashMap, AHashSet};
use rdkafka::{
    ClientConfig, Message,
    consumer::{Consumer, StreamConsumer},
    message::BorrowedMessage,
};
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
};
use std::{
    marker::PhantomData,
    sync::{Arc, LazyLock},
};
use tokio::{
    sync::Notify,
    time::{self, Duration, Instant, MissedTickBehavior},
};
use tracing::{error, info};
use uuid::Uuid;

use crate::config::CacheConfig;
use unis::{
    UniResponse,
    cache::{Cache, Evt},
    domain::{Aggregate, EventEnum},
    errors::UniError,
    name::Name,
};

static CONFIG: LazyLock<ClientConfig> = LazyLock::new(|| {
    let mut config = ClientConfig::new();
    config
        .set("bootstrap.servers", &CacheConfig::get().bootstrap)
        .set("group.id", &CacheConfig::get().group)
        .set("auto.offset.reset", "earliest")
        .set("enable.auto.commit", "false")
        .set("enable.auto.offset.store", "false")
        .set("isolation.level", "read_committed");
    config
});

/// Kafka 缓存器结构
pub struct KafkaCache<E>
where
    E::A: Aggregate + Name,
    E: EventEnum,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    _marker: PhantomData<E>,
}

impl<A, E> Cache<A, E> for KafkaCache<E>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    async fn launch(ctx: &'static unis::app::Context) -> Result<(), String> {
        let tc = CONFIG
            .create::<StreamConsumer>()
            .map_err(|e| e.to_string())?;
        let name = A::name();

        tc.subscribe(&[name])
            .map_err(|e| format!("订阅聚合事件流失败：{e}"))?;
        info!(name, "成功订阅聚合事件流");
        ctx.spawn_notify(move |ready, notify| Self::consume(tc, ready, notify))
            .await;
        Ok(())
    }
}

impl<A, E> KafkaCache<E>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    async fn consume(tc: StreamConsumer, ready: Arc<Notify>, notify: Arc<Notify>) {
        let name = A::name();
        let mut caches: AHashMap<Uuid, (A, Instant)> = AHashMap::new();
        let mut ids: AHashSet<Uuid> = AHashSet::new();
        let start = Instant::now();
        // TODO：缓存刷新间隔
        let mut interval = time::interval_at(start, Duration::from_mins(30));
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let notified = notify.notified();
        tokio::pin!(notified);
        ready.notify_one();
        loop {
            tokio::select! {
                biased;
                _ = &mut notified => {
                    info!(name, "收到关闭信号，开始优雅退出");
                    break;
                }
                _ = interval.tick() => {
                    todo!()
                }
                data = tc.recv() => match data {
                    Ok(msg) => {
                        match Self::process_message(&msg) {
                            Ok(Some(Evt { agg_id, revision, evt })) => {
                                let agg = caches.get_mut(&agg_id);
                                ids.insert(agg_id);
                            }
                            Ok(None) => (),
                            Err(e) => error!(name, error = ?e, "处理消息失败"),
                        }
                    }
                    Err(e) => error!(name, error = ?e, "消息错误"),
                }
            }
        }
    }

    fn process_message(msg: &BorrowedMessage<'_>) -> Result<Option<Evt<E>>, UniError> {
        let agg_id = crate::get_agg_key(msg)?;
        let headers = msg.headers().ok_or("消息头不存在")?;
        let revision = crate::get_revision(headers)?;
        if crate::get_response(headers)? == UniResponse::Success {
            let evt_data = msg.payload().ok_or("空消息体")?;
            Ok(Some(Evt {
                agg_id,
                revision,
                evt: E::from_bytes(evt_data)?,
            }))
        } else {
            Ok(None)
        }
    }
}
