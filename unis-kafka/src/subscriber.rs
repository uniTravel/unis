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
    marker::PhantomData,
    sync::{Arc, Mutex},
};
use tokio::sync::{Semaphore, mpsc};
use tracing::{debug, error, info};

use crate::config::subscriber::SubscriberConfig;
use unis::{
    app::{Gate, Name},
    config::SubscribeConfig,
    diagnose::{BACK, Cause, READ, UniError},
    domain::{Aggregate, CommandEnum, EventEnum},
    subscriber::{Aggregator, Com, Subscriber},
};

pub use unis::app::app;

struct SubscriberContext<A, C, E>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    app: &'static unis::app::App,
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
        let name = self.name;
        match rebalance {
            Rebalance::Assign(tpl) => {
                let app = self.app;
                let cfg = self.cfg;
                if let Err(e) = c.pause(*tpl) {
                    error!(name, cause = BACK, "暂停消费失败：{e}");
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
                        app.spawn(Aggregator::<A, C, E>::launch(
                            app, name, cfg, stream, semaphore, rx,
                        ));
                    } else {
                        let stream = Arc::new(shared::Stream::new(partition, warmup_tx));
                        let semaphore = Arc::new(Semaphore::new(cfg.sems));
                        app.spawn(Aggregator::<A, C, E>::launch(
                            app, name, cfg, stream, semaphore, rx,
                        ));
                    }
                    parts.push((partition, tx));
                }
            }
            Rebalance::Revoke(tpl) => {
                let pids: AHashSet<i32> = tpl.elements().iter().map(|e| e.partition()).collect();
                if pids.len() > 0 {
                    let mut t = self.parts.lock().unwrap();
                    t.retain(|(p, _)| !pids.contains(p));
                    info!(name, "再平衡交出分区 {:?}", pids);
                }
            }
            Rebalance::Error(e) => error!(name, cause = BACK, "再平衡出错，分配已被清空：{e}"),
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
    async fn launch(app: &'static unis::app::App) {
        let cfg_subscriber = SubscriberConfig::get();
        let name = A::name();
        let cfg_name = name.rsplit(".").next().expect("获取聚合名称失败");
        let settings = cfg_subscriber
            .cc
            .get(cfg_name)
            .expect("获取订阅者消费配置失败");
        let name_com = A::name_com();
        let cfg = cfg_subscriber.subscriber.get(cfg_name);

        let mut config = ClientConfig::new();
        for (key, value) in settings {
            config.set(key, value);
        }
        config.set("bootstrap.servers", &cfg_subscriber.bootstrap);
        config.set("group.id", name_com);
        config.set("group.protocol", "consumer");

        let (warmup_tx, warmup_rx) = mpsc::unbounded_channel::<i32>();
        let (unassign_tx, unassign_rx) = mpsc::unbounded_channel::<i32>();
        let cc: StreamConsumer<SubscriberContext<A, C, E>> = config
            .create_with_context(SubscriberContext {
                app,
                name,
                cfg,
                warmup_tx,
                unassign_tx,
                parts: Mutex::new(Vec::new()),
            })
            .expect("订阅者消费创建失败");
        cc.subscribe(&[name_com]).expect("订阅命令流失败");
        info!(name, "成功订阅命令流");

        app.spawn(Self::consume(
            app,
            name,
            name_com,
            cc,
            warmup_rx,
            unassign_rx,
        ));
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
        app: &'static unis::app::App,
        name: &'static str,
        name_com: &'static str,
        cc: StreamConsumer<SubscriberContext<A, C, E>>,
        mut warmup_rx: mpsc::UnboundedReceiver<i32>,
        mut unassign_rx: mpsc::UnboundedReceiver<i32>,
    ) {
        let sc = cc.context();
        let ct = app.cancellation();
        let mut gate = app.gate();
        if let Err(_) = gate.wait_for(|g| *g != Gate::Pending).await {
            debug!(name, "启动闸门通道发送端已关闭");
            return;
        }
        if *gate.borrow() == Gate::Cancel {
            return;
        }
        info!(name, "启动命令消费");

        loop {
            tokio::select! {
                biased;
                _ = ct.cancelled() => {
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
                                error!(name, cause = BACK, "分区 {partition} 恢复消费失败：{e}");
                            }
                        }
                        None => debug!(name, "预热分区通道发送端已关闭"),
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
                                        error!(name, cause = BACK, "分区 {partition} 增量解绑失败：{e}");
                                    }
                                    parts.swap_remove(idx);
                                }
                                None => info!(name, "分区 {partition} 已移除"),
                            }
                        }
                        None => debug!(name, "解绑分区通道发送端已关闭"),
                    }
                }
                data = cc.recv() => match data {
                    // TODO：自动提交完成时恰巧崩溃，在途的消息会丢
                    Ok(msg) => {
                        match Self::process_message(&msg) {
                            Ok(com) => {
                                let agg_id = com.agg_id;
                                match {
                                    let parts = sc.parts.lock().unwrap();
                                    parts.iter().find(|(k, _)| *k == msg.partition()).map(|(_, tx)| tx.clone())
                                } {
                                    Some(tx) => {
                                        if let Err(_) = tx.send(com).await {
                                            debug!(name, %agg_id, "转发命令失败");
                                        }
                                    }
                                    None => error!(name, %agg_id, "获取分区通道发送者失败"),
                                }
                            }
                            Err(e) => error!(name, cause = e.code(), "{e}"),
                        }
                    }
                    Err(e) => error!(name, cause = READ, "拉取消息错误：{e}"),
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
