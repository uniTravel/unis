use ahash::{AHashMap, AHashSet};
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
    ser::allocator::Arena,
};
use std::{marker::PhantomData, sync::Arc};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc},
    time::{self, Duration, Instant, MissedTickBehavior},
};
use tracing::{Instrument, debug, error, info, info_span, warn};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use uuid::Uuid;

use crate::{
    UniResponse,
    app::{App, Init, Name},
    config::SubscribeConfig,
    diagnose::Cause,
    domain::{Aggregate, CommandEnum, EventEnum},
    reader::Reader,
    subscriber::{Com, Stream},
};

/// 聚合器结构
pub struct Aggregator<A, C, E>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    _marker: PhantomData<C>,
}

impl<A, C, E> Aggregator<A, C, E>
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    /// 启动聚合器
    pub async fn launch(
        app: &'static App,
        name: &'static str,
        cfg: &SubscribeConfig,
        stream: Arc<impl Stream>,
        semaphore: Arc<Semaphore>,
        mut rx: mpsc::Receiver<Com<C>>,
    ) {
        app.send(Init::Launch(name));
        let Ok(latest) = cfg.retain.try_into() else {
            error!("{name}：缓存保留时长数据转换错误");
            app.send(Init::Fail);
            return;
        };
        let mut caches: AHashMap<
            Uuid,
            (
                mpsc::UnboundedSender<(Com<C>, OwnedSemaphorePermit)>,
                Instant,
            ),
        > = AHashMap::new();
        let start = Instant::now();
        let mut interval = time::interval_at(start, Duration::from_mins(cfg.interval));
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);

        info!(name, "开始恢复最近 {latest} 小时的聚合操作记录");
        match stream.restore(name, latest).await {
            Ok(agg_coms) => {
                for (agg_id, (evts, coms)) in agg_coms {
                    match Reader::<A>::load(agg_id).await {
                        Ok(mut agg) => {
                            let checkpoint = agg.revision();
                            for (revision, evt_data) in evts {
                                if revision > checkpoint {
                                    match E::from_bytes(&evt_data) {
                                        Ok(evt) => evt.replay(&mut agg),
                                        Err(e) => {
                                            error!("{name} 重播事件失败: {e}");
                                            app.send(Init::Fail);
                                            return;
                                        }
                                    }
                                }
                            }
                            let (agg_tx, agg_rx) =
                                mpsc::unbounded_channel::<(Com<C>, OwnedSemaphorePermit)>();
                            tokio::spawn(Self::process(
                                name,
                                agg,
                                Arc::clone(&stream),
                                coms,
                                agg_rx,
                            ));
                            caches.insert(agg_id, (agg_tx, Instant::now()));
                        }
                        Err(e) => {
                            error!("{name} 获取聚合读模型失败：{e}");
                            app.send(Init::Fail);
                            return;
                        }
                    }
                }
            }
            Err(e) => {
                error!("{name} 恢复聚合操作记录失败：{e}");
                app.send(Init::Fail);
                return;
            }
        }
        info!(name, "成功恢复最近 {latest} 小时的聚合操作记录");
        info!(name, "聚合器准备就绪");
        app.send(Init::Success);
        stream.warmed(name).await;

        loop {
            tokio::select! {
                biased;
                _ = interval.tick() => {
                    match caches.len() {
                        len if len <= cfg.low => (),
                        len if len > cfg.high => {
                            let mut retain = cfg.retain;
                            caches.retain(|_, (_, t)| t.elapsed() < Duration::from_hours(retain));
                            while caches.len() > cfg.high {
                                retain = retain / 2;
                                caches.retain(|_, (_, t)| t.elapsed() < Duration::from_hours(retain));
                            }
                            if retain < 4 {
                                warn!(name, "实际缓存保留时长 {retain}, 若重复出现，应调整缓存容量上限");
                            }
                        },
                        _ => {
                            caches.retain(|_, (_, t)| t.elapsed() < Duration::from_hours(cfg.retain));
                        }
                    }
                }
                data = rx.recv() => match data {
                    Some(com) => {
                        let sp = info_span!("dispatch");
                        let _ = sp.set_parent(com.cx.clone());
                        async {
                            let agg_id = com.agg_id;
                            info!(name, %agg_id, "申请许可");
                            match semaphore.clone().acquire_owned().await {
                                Ok(permit) => {
                                    info!(name, %agg_id, "开始分派命令");
                                    if let Some((agg_tx, instant)) = caches.get_mut(&agg_id) {
                                        *instant = Instant::now();
                                        if let Err(_) = agg_tx.send((com, permit)) {
                                            debug!(name, %agg_id, "分派命令失败");
                                        }
                                    } else {
                                        info!(name, %agg_id, "创建命令处理器");
                                        if com.com.ctor() {
                                            let agg = A::new(agg_id);
                                            let (agg_tx, agg_rx) = mpsc::unbounded_channel::<(Com<C>, OwnedSemaphorePermit)>();
                                            tokio::spawn(Self::process(
                                                name,
                                                agg,
                                                Arc::clone(&stream),
                                                AHashSet::new(),
                                                agg_rx,
                                            ));
                                            if let Err(_) = agg_tx.send((com, permit)) {
                                                debug!(name, %agg_id, "分派命令失败");
                                            }
                                            caches.insert(agg_id, (agg_tx, Instant::now()));
                                        } else {
                                            match Reader::<A>::load(agg_id).await {
                                                Ok(agg) => {
                                                    let (agg_tx, agg_rx) = mpsc::unbounded_channel::<(Com<C>, OwnedSemaphorePermit)>();
                                                    tokio::spawn(Self::process(
                                                        name,
                                                        agg,
                                                        Arc::clone(&stream),
                                                        AHashSet::new(),
                                                        agg_rx,
                                                    ));
                                                    if let Err(_) = agg_tx.send((com, permit)) {
                                                        debug!(name, %agg_id, "分派命令失败");
                                                    }
                                                    caches.insert(agg_id, (agg_tx, Instant::now()));
                                                }
                                                Err(_) => {
                                                    stream
                                                        .respond(
                                                            name,
                                                            agg_id,
                                                            com.com_id,
                                                            com.span_id,
                                                            UniResponse::CacheError,
                                                            permit,
                                                        )
                                                        .await;
                                                }
                                            }
                                        }
                                    }
                                }
                                Err(_) => error!(name, %agg_id, "获取信号许可失败"),
                            }
                        }.instrument(sp).await;
                    }
                    None => {
                        info!(name, "命令通道发送端已关闭，聚合器稍后将停止工作");
                        break;
                    }
                }
            }
        }
    }

    async fn process(
        name: &'static str,
        mut agg: A,
        stream: Arc<impl Stream>,
        mut coms: AHashSet<[u8; 16]>,
        mut agg_rx: mpsc::UnboundedReceiver<(Com<C>, OwnedSemaphorePermit)>,
    ) {
        let mut arena = Arena::new();

        loop {
            match agg_rx.recv().await {
                Some((
                    Com {
                        agg_id,
                        com_id,
                        span_id,
                        cx,
                        com,
                    },
                    permit,
                )) => {
                    let sp = info_span!("apply");
                    let _ = sp.set_parent(cx);
                    async {
                        if coms.contains(&com_id) {
                            warn!(name, %agg_id, "重复提交命令");
                            stream
                                .respond(
                                    name,
                                    agg_id,
                                    com_id,
                                    span_id,
                                    UniResponse::Duplicate,
                                    permit,
                                )
                                .await;
                            return;
                        }
                        let mut na = agg.clone();
                        match com.apply(&mut na).await {
                            Ok(evt) => match evt.to_bytes(&mut arena) {
                                Ok(bytes) => {
                                    if stream
                                        .write(
                                            name,
                                            agg_id,
                                            com_id,
                                            span_id,
                                            na.revision(),
                                            bytes,
                                            permit,
                                        )
                                        .await
                                    {
                                        agg = na;
                                        coms.insert(com_id);
                                        debug!(name, %agg_id, "聚合版本：{}", agg.revision());
                                    }
                                }
                                Err(e) => {
                                    error!(name, %agg_id, cause = e.code(), "事件{e}");
                                    stream
                                        .respond(
                                            name,
                                            agg_id,
                                            com_id,
                                            span_id,
                                            UniResponse::CodeError,
                                            permit,
                                        )
                                        .await;
                                }
                            },
                            Err(e) => {
                                error!(name, %agg_id, cause = e.code(), "{e}");
                                stream
                                    .respond(
                                        name,
                                        agg_id,
                                        com_id,
                                        span_id,
                                        UniResponse::CheckError,
                                        permit,
                                    )
                                    .await;
                            }
                        }
                    }
                    .instrument(sp)
                    .await;
                }
                None => break,
            }
        }
    }
}
