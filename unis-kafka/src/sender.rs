//! # Kafka 发送者

use ahash::RandomState;
use dashmap::DashMap;
use opentelemetry::trace::TraceContextExt;
use rdkafka::{
    ClientConfig, Message,
    consumer::{Consumer, StreamConsumer},
    message::{BorrowedMessage, Header, OwnedHeaders},
    producer::{FutureProducer, FutureRecord, future_producer::Delivery},
};
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
    ser::allocator::Arena,
};
use std::{
    marker::PhantomData,
    sync::{Arc, LazyLock},
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Duration, Instant, MissedTickBehavior, interval_at},
};
use tracing::{Instrument, debug, error, info, info_span, warn};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use uuid::Uuid;

use crate::config::sender::SenderConfig;
use unis::{
    UniResponse,
    app::{Gate, Name},
    config::SendConfig,
    diagnose::{Cause, READ, SEND, UniError},
    domain::{Aggregate, CommandEnum, EventEnum},
    sender::{Sender, Todo},
};

pub use unis::app::app;

static SHARED_CP: LazyLock<Arc<FutureProducer>> = LazyLock::new(|| {
    let mut config = ClientConfig::new();
    config.set("bootstrap.servers", &SenderConfig::get().bootstrap);
    Arc::new(config.create().expect("共享的聚合命令生产者创建失败"))
});

static CP_CONFIG: LazyLock<ClientConfig> = LazyLock::new(|| {
    let mut config = ClientConfig::new();
    for (key, value) in SenderConfig::get().cp.clone() {
        config.set(key, value);
    }
    config.set("bootstrap.servers", &SenderConfig::get().bootstrap);
    config
});

/// Kafka 发送者结构
pub struct KafkaSender<C>
where
    C::A: Aggregate + Name,
    C: CommandEnum,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    C::E: EventEnum<A = C::A>,
    <C::E as Archive>::Archived: Deserialize<C::E, Strategy<Pool, Error>>,
{
    name: &'static str,
    tx: mpsc::UnboundedSender<Todo<C::A, C, C::E>>,
    _marker: PhantomData<C>,
}

impl<A, C, E> Sender<A, C, E> for KafkaSender<C>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    #[inline(always)]
    fn send(&self, todo: Todo<A, C, E>) -> Result<(), mpsc::error::SendError<Todo<A, C, E>>> {
        self.tx.send(todo)
    }

    #[inline(always)]
    fn name(&self) -> &'static str {
        self.name
    }

    async fn new(app: &'static unis::app::App) -> Self {
        let cfg_sender = SenderConfig::get();
        let name = A::name();
        let cfg_name = name.rsplit(".").next().expect("获取聚合名称失败");
        let settings = cfg_sender.tc.get(cfg_name).expect("获取发送者消费配置失败");
        let cfg = cfg_sender.sender.get(cfg_name);
        let producer = match cfg.hotspot {
            true => Arc::new(CP_CONFIG.create().expect("聚合命令生产者创建失败")),
            false => SHARED_CP.clone(),
        };
        info!(name, "成功创建命令生产者");

        let mut config = ClientConfig::new();
        for (key, value) in settings {
            config.set(key, value);
        }
        config.set("bootstrap.servers", &cfg_sender.bootstrap);
        config.set("group.id", format!("{name}-{}", cfg_sender.hostname));
        let tc: Arc<StreamConsumer> = Arc::new(config.create().expect("发送者消费创建失败"));
        tc.subscribe(&[name]).expect("订阅事件流失败");
        info!(name, "成功订阅事件流");

        let (tx, rx) = mpsc::unbounded_channel::<Todo<A, C, E>>();
        app.spawn(Self::consume(app, name, tc, tx.clone()));
        app.spawn(Self::respond(app, name, producer, cfg, rx));

        Self {
            name,
            tx,
            _marker: PhantomData,
        }
    }
}

impl<A, C, E> KafkaSender<C>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    async fn respond(
        app: &'static unis::app::App,
        name: &'static str,
        producer: Arc<FutureProducer>,
        cfg: &SendConfig,
        mut rx: mpsc::UnboundedReceiver<Todo<A, C, E>>,
    ) {
        let name_com = A::name_com();
        let mut arena = Arena::new();
        let rs: Arc<
            DashMap<
                [u8; 16],
                (
                    Option<oneshot::Sender<Result<Vec<u8>, UniResponse>>>,
                    Option<Result<Vec<u8>, UniResponse>>,
                    Instant,
                ),
                RandomState,
            >,
        > = Arc::new(DashMap::with_hasher(RandomState::new()));
        let start = Instant::now();
        let mut interval = interval_at(start, Duration::from_mins(cfg.interval));
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        app.send(unis::app::Init::Success);

        let ct = app.cancellation();
        let mut gate = app.gate();
        if let Err(_) = gate.wait_for(|g| *g != Gate::Pending).await {
            debug!(name, "启动闸门通道发送端已关闭");
            return;
        }
        if *gate.borrow() == Gate::Cancel {
            return;
        }
        info!(name, "启动命令处理");

        loop {
            tokio::select! {
                biased;
                _ = ct.cancelled() => {
                    info!(name, "收到关闭信号，开始优雅退出");
                    break;
                }
                _ = interval.tick() => {
                    rs.retain(|_, (_, _, t)| t.elapsed() < Duration::from_mins(cfg.retain));
                }
                data = rx.recv() => match data {
                    Some(Todo::Reply { agg_id, com_id, cx, com, res_tx }) => {
                        let sp = info_span!("commit");
                        let _ = sp.set_parent(cx.clone());
                        let trace_id = Uuid::from_bytes(com_id);
                        sp.in_scope(|| {
                            info!(name, %agg_id, %trace_id, "开始提交命令");
                            match rs.remove(&com_id) {
                                Some((_, (Some(rep), None, _))) => {
                                    warn!(name, %agg_id, "已有相同的积压命令");
                                    if let Err(_) = rep.send(Err(UniResponse::Conflict)) {
                                        warn!(name, %agg_id, "命令结果反馈通道已关闭");
                                    }
                                    rs.insert(com_id, (Some(res_tx), None, Instant::now()));
                                    info!(name, %agg_id, "以新的命令反馈通道替换原有");
                                }
                                Some((_, (None, Some(res), _))) => {
                                    info!(name, %agg_id, "已有命令结果");
                                    if let Err(_) = res_tx.send(res) {
                                        warn!(name, %agg_id, "命令结果反馈通道已关闭");
                                    }
                                }
                                Some(_) => error!(name, %agg_id, "请求反馈进入非法处理分支"),
                                None => match com.to_bytes(&mut arena) {
                                    Ok(bytes) => {
                                        let producer = Arc::clone(&producer);
                                        let rs = Arc::clone(&rs);
                                        let otel_span = cx.span();
                                        let span_id = otel_span.span_context().span_id().to_bytes();
                                        let trace_flags = otel_span.span_context().trace_flags().to_u8();
                                        tokio::spawn(async move {
                                            let sp = info_span!("send");
                                            let _ = sp.set_parent(cx);
                                            async {
                                                let record = FutureRecord::to(name_com)
                                                    .payload(bytes.as_slice())
                                                    .key(agg_id.as_bytes())
                                                    .headers(OwnedHeaders::new_with_capacity(3)
                                                        .insert(Header {
                                                            key: "com_id",
                                                            value: Some(&com_id),
                                                        })
                                                        .insert(Header {
                                                            key: "span_id",
                                                            value: Some(&span_id),
                                                        })
                                                        .insert(Header {
                                                            key: "trace_flags",
                                                            value: Some(&[trace_flags]),
                                                        }));
                                                match producer
                                                    .send(record, SenderConfig::get().timeout)
                                                    .await
                                                    .map(
                                                        |Delivery {
                                                            partition,
                                                            offset,
                                                            timestamp: _timestamp,
                                                        }| {
                                                            debug!(name, %agg_id, "命令写入分区 {partition} 偏移 {offset}");
                                                        },
                                                    ) {
                                                    Ok(()) => {
                                                        rs.insert(com_id, (Some(res_tx), None, Instant::now()));
                                                        info!(name, %agg_id, "命令已写入 Kafka");
                                                    }
                                                    Err((e,_)) => {
                                                        error!(name, %agg_id, cause = SEND, "{e}");
                                                        if let Err(_) = res_tx.send(Err(UniResponse::SendError)) {
                                                            warn!(name, %agg_id, "命令结果反馈通道已关闭");
                                                        }
                                                    }
                                                }
                                            }.instrument(sp).await;
                                        });
                                    }
                                    Err(e) => {
                                        error!(name, %agg_id, cause = e.code(), "{e}");
                                        if let Err(_) = res_tx.send(Err(UniResponse::CodeError)) {
                                            warn!(name, %agg_id, "命令结果反馈通道已关闭");
                                        }
                                    }
                                }
                            }
                        });
                    }
                    Some(Todo::Response { agg_id, com_id, res }) => {
                        match rs.remove(&com_id) {
                            Some((_, (Some(res_tx), None, _))) => {
                                if let Err(_) = res_tx.send(res) {
                                    warn!(name, %agg_id, "命令结果反馈通道已关闭");
                                }
                            }
                            Some(_) => error!(name, %agg_id, "发送反馈进入非法处理分支"),
                            None => {
                                rs.insert(com_id, (None, Some(res), Instant::now()));
                            }
                        }
                    }
                    None => {
                        info!(name, "发送端已关闭，响应处理器稍后将停止工作");
                        break;
                    }
                }
            }
        }
    }

    async fn consume(
        app: &'static unis::app::App,
        name: &'static str,
        tc: Arc<StreamConsumer>,
        tx: mpsc::UnboundedSender<Todo<A, C, E>>,
    ) {
        let ct = app.cancellation();
        let mut gate = app.gate();
        if let Err(_) = gate.wait_for(|g| *g != Gate::Pending).await {
            debug!(name, "启动闸门通道发送端已关闭");
            return;
        }
        if *gate.borrow() == Gate::Cancel {
            return;
        }
        info!(name, "启动事件消费");

        loop {
            tokio::select! {
                biased;
                _ = ct.cancelled() => {
                    info!(name, "收到关闭信号，开始优雅退出");
                    break;
                }
                data = tc.recv() => match data {
                    Ok(msg) => match process_message(&msg) {
                        Ok((agg_id, com_id, res)) => {
                            if let Err(_) = tx.send(Todo::Response { agg_id, com_id, res }) {
                                debug!(name, %agg_id, "发送命令结果失败");
                            }
                        }
                        Err(e) => error!(name, cause = e.code(), "{e}"),
                    }
                    Err(e) => error!(name, cause = READ, "拉取消息错误：{e}"),
                }
            }
        }
    }
}

fn process_message(
    msg: &BorrowedMessage<'_>,
) -> Result<(Uuid, [u8; 16], Result<Vec<u8>, UniResponse>), UniError> {
    let agg_id = crate::get_agg_key(msg)?;
    let headers = msg.headers().ok_or("消息头不存在")?;
    let com_id = crate::get_com_id(headers)?;
    let res = crate::get_response(headers)?;

    match res {
        UniResponse::Success => Ok((
            agg_id,
            com_id,
            Ok(msg.payload().ok_or("消息体不存在")?.to_vec()),
        )),
        res => Ok((agg_id, com_id, Err(res))),
    }
}
