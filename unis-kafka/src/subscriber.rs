//! # Kafka 订阅者

mod hotsopt;
mod shared;
mod stream;

use ahash::AHashSet;
use opentelemetry::{
    Context, SpanId, TraceFlags, TraceId,
    trace::{SpanContext, TraceContextExt},
};
use rdkafka::{
    ClientConfig, ClientContext, Message, TopicPartitionList,
    consumer::{BaseConsumer, Consumer, ConsumerContext, Rebalance, StreamConsumer},
    message::BorrowedMessage,
};
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
};
use std::{
    any::TypeId,
    marker::PhantomData,
    sync::{Arc, Mutex},
};
use tokio::sync::{Notify, Semaphore, mpsc};
use tracing::{error, info};

use crate::config::SubscriberConfig;
use unis::{
    aggregator::Aggregator,
    config::SubscribeConfig,
    domain::{Aggregate, CommandEnum, EventEnum},
    errors::UniError,
    name::Name,
    subscriber::{self, Com, Subscriber},
};

pub use unis::app::context;

struct SubscriberContext<A, C, E>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    ctx: &'static unis::app::Context,
    name: &'static str,
    cfg: &'static SubscribeConfig,
    warmup_tx: mpsc::UnboundedSender<i32>,
    unassign_tx: mpsc::UnboundedSender<i32>,
    parts: Mutex<Vec<(i32, mpsc::Sender<Com<C>>)>>,
}

impl<A, C, E> ClientContext for SubscriberContext<A, C, E>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
}
impl<A, C, E> ConsumerContext for SubscriberContext<A, C, E>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    fn post_rebalance(&self, c: &BaseConsumer<Self>, rebalance: &Rebalance<'_>) {
        match rebalance {
            Rebalance::Assign(tpl) => {
                let name = self.name;
                let ctx = self.ctx;
                let cfg = self.cfg;
                if let Err(e) = c.pause(*tpl) {
                    error!(name, error = ?e, "暂停消费失败");
                }

                let tpl = tpl.elements();
                let mut parts = self.parts.lock().unwrap();
                for tp in tpl {
                    let partition = tp.partition();
                    let (tx, rx) = mpsc::channel(self.cfg.buffer);
                    let warmup_tx = self.warmup_tx.clone();
                    if cfg.hotspot {
                        let unassign_tx = self.unassign_tx.clone();
                        let stream =
                            Arc::new(hotsopt::Stream::new(partition, warmup_tx, unassign_tx));
                        let semaphore = Arc::new(Semaphore::new(stream.sems));
                        tokio::spawn(async move {
                            ctx.spawn(move |ready| {
                                Aggregator::<A, C, E>::launch(
                                    name, cfg, stream, semaphore, rx, ready,
                                )
                            })
                            .await;
                        });
                    } else {
                        let stream = Arc::new(shared::Stream::new(partition, warmup_tx));
                        let semaphore = Arc::new(Semaphore::new(cfg.sems));
                        tokio::spawn(async move {
                            ctx.spawn(move |ready| {
                                Aggregator::<A, C, E>::launch(
                                    name, cfg, stream, semaphore, rx, ready,
                                )
                            })
                            .await;
                        });
                    }
                    parts.push((partition, tx));
                }
            }
            Rebalance::Revoke(tpl) => {
                let name = self.name;
                let pids: AHashSet<i32> = tpl.elements().iter().map(|e| e.partition()).collect();
                if pids.len() > 0 {
                    let mut t = self.parts.lock().unwrap();
                    t.retain(|(p, _)| !pids.contains(p));
                    info!(name, "再平衡交出分区 {:?}", pids);
                }
            }
            Rebalance::Error(e) => error!(error = ?e, "再平衡出错，分配已被清空"),
        }
    }
}

/// Kafka 订阅者结构
pub struct KafkaSubscriber<C>
where
    C::A: Aggregate + Name,
    <C::A as Archive>::Archived: Deserialize<C::A, Strategy<Pool, Error>>,
    C: CommandEnum,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    C::E: EventEnum<A = C::A>,
    <C::E as Archive>::Archived: Deserialize<C::E, Strategy<Pool, Error>>,
{
    _marker: PhantomData<C>,
}

impl<A, C, E> Subscriber<A, C, E> for KafkaSubscriber<C>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    async fn launch(ctx: &'static unis::app::Context) -> Result<(), String> {
        {
            let mut types = subscriber::TYPES.lock().unwrap();
            if !types.insert(TypeId::of::<C>()) {
                return Err("重复启动命令订阅者".to_string());
            }
        }
        let cfg_subscriber = SubscriberConfig::get();
        let name = A::name();
        let cfg_name = name.rsplit(".").next().ok_or("获取聚合名称失败")?;
        let settings = cfg_subscriber
            .cc
            .get(cfg_name)
            .ok_or("获取订阅者消费配置失败")?;
        let name_com = A::name_com();
        let mut config = ClientConfig::new();
        for (key, value) in settings {
            config.set(key, value);
        }
        config.set("bootstrap.servers", &cfg_subscriber.bootstrap);
        config.set("group.id", name_com);
        config.set("group.protocol", "consumer");

        let cfg = cfg_subscriber.subscriber.get(cfg_name);
        let (warmup_tx, warmup_rx) = mpsc::unbounded_channel::<i32>();
        let (unassign_tx, unassign_rx) = mpsc::unbounded_channel::<i32>();
        let cc: StreamConsumer<SubscriberContext<A, C, E>> = config
            .create_with_context(SubscriberContext {
                ctx,
                name,
                cfg,
                warmup_tx,
                unassign_tx,
                parts: Mutex::new(Vec::new()),
            })
            .map_err(|e| format!("订阅者消费创建失败：{e}"))?;
        cc.subscribe(&[name_com])
            .map_err(|e| format!("订阅聚合命令流失败：{e}"))?;
        info!(name, "成功订阅聚合命令流");

        ctx.spawn_notify(move |ready, notify| {
            Self::consume(cc, warmup_rx, unassign_rx, ready, notify)
        })
        .await;
        Ok(())
    }
}

impl<A, C, E> KafkaSubscriber<C>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    async fn consume(
        cc: StreamConsumer<SubscriberContext<A, C, E>>,
        mut warmup_rx: mpsc::UnboundedReceiver<i32>,
        mut unassign_rx: mpsc::UnboundedReceiver<i32>,
        ready: Arc<Notify>,
        notify: Arc<Notify>,
    ) {
        let name = A::name();
        let name_com = A::name_com();
        let sc = cc.context();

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
                warmup = warmup_rx.recv() => {
                    match warmup {
                        Some(partition) => {
                            info!(name, "分区 {partition} 完成预热");
                            let mut tpl = TopicPartitionList::new();
                            tpl.add_partition(name_com, partition);
                            if let Err(e) = cc.resume(&tpl) {
                                error!(name, error = ?e, "分区 {partition} 恢复消费失败");
                            }
                        }
                        None => error!(name, "预热分区发送端已关闭"),
                    }
                }
                unassign = unassign_rx.recv() => {
                    match unassign {
                        Some(partition) => {
                            let mut parts = sc.parts.lock().unwrap();
                            match parts.iter().position(|(k,_)| *k == partition) {
                                Some(idx) => {
                                    info!(name, "分区 {partition} 收到解绑通知");
                                    let mut tpl = TopicPartitionList::new();
                                    tpl.add_partition(name_com, partition);
                                    if let Err(e) = cc.incremental_unassign(&tpl) {
                                        error!(name, error = ?e, "分区 {partition} 增量解绑失败");
                                    }
                                    parts.swap_remove(idx);
                                }
                                None => info!(name, "分区 {partition} 已移除"),
                            }
                        }
                        None => error!(name, "解绑分区发送端已关闭"),
                    }
                }
                data = cc.recv() => match data {
                    Ok(msg) => {
                        match Self::process_message(&msg) {
                            Ok(com) => {
                                let agg_id = com.agg_id;
                                match {
                                    let parts = sc.parts.lock().unwrap();
                                    parts.iter().find(|(k, _)| *k == msg.partition()).map(|(_, tx)| tx.clone())
                                } {
                                    Some(tx) => {
                                        if let Err(e) = tx.send(com).await {
                                            error!(name, %agg_id, error = ?e, "提交聚合命令失败");
                                        }
                                    }
                                    None => error!(name, %agg_id, "获取分区通道发送者失败"),
                                }
                            }
                            Err(e) => error!(name, error = ?e, "处理消息失败"),
                        }
                    }
                    Err(e) => error!(name, error = ?e, "消息错误"),
                }
            }
        }
    }

    fn process_message(msg: &BorrowedMessage<'_>) -> Result<Com<C>, UniError> {
        let agg_id = crate::get_agg_key(msg)?;
        let headers = msg.headers().ok_or("消息头不存在")?;
        let com_id = crate::get_com_id(headers)?;
        let span_id = crate::get_span_id(headers)?;
        let trace_flags = crate::get_trace_flags(headers)?;
        let span_context = SpanContext::new(
            TraceId::from_bytes(com_id),
            SpanId::from_bytes(span_id),
            TraceFlags::new(trace_flags),
            false,
            Default::default(),
        );
        let cx = Context::new().with_remote_span_context(span_context);
        let com_data = msg.payload().ok_or("空消息体")?;
        Ok(Com {
            agg_id,
            com_id,
            span_id,
            cx,
            com: C::from_bytes(com_data)?,
        })
    }
}
