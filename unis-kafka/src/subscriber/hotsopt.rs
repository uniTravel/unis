use rdkafka::{
    ClientConfig,
    error::KafkaError,
    message::{Header, OwnedHeaders},
    producer::{FutureProducer, FutureRecord, future_producer::Delivery},
    types::RDKafkaErrorCode,
};
use rkyv::util::AlignedVec;
use std::sync::{Arc, LazyLock};
use tokio::{
    sync::{OwnedSemaphorePermit, mpsc},
    time::Duration,
};
use tracing::{Instrument, Span, debug, error, info};
use uuid::Uuid;

use crate::config::subscriber::SubscriberConfig;
use unis::{
    UniResponse,
    diagnose::{UniError, WRITE},
    subscriber,
};

static TP_CONFIG: LazyLock<ClientConfig> = LazyLock::new(|| {
    let mut config = ClientConfig::new();
    for (key, value) in &SubscriberConfig::get().tp {
        config.set(key, value);
    }
    config.set("bootstrap.servers", &SubscriberConfig::get().bootstrap);
    config.set("enable.idempotence", "true");
    config
});

pub(crate) struct Stream {
    partition: i32,
    producer: Arc<FutureProducer>,
    warmup_tx: mpsc::UnboundedSender<i32>,
    unassign_tx: mpsc::UnboundedSender<i32>,
    pub sems: usize,
}

impl Stream {
    pub fn new(
        partition: i32,
        warmup_tx: mpsc::UnboundedSender<i32>,
        unassign_tx: mpsc::UnboundedSender<i32>,
    ) -> Self {
        let producer = Arc::new(TP_CONFIG.create().expect("聚合类型生产者创建失败"));
        let sems: usize = TP_CONFIG
            .get("queue.buffering.max.messages")
            .expect("queue.buffering.max.messages 配置项不存在")
            .parse()
            .expect("queue.buffering.max.messages 配置值应为 usize 类型");
        let sems = sems / 10 * 8;
        Self {
            partition,
            producer,
            warmup_tx,
            unassign_tx,
            sems,
        }
    }
}

impl subscriber::Stream for Stream {
    async fn restore(
        &self,
        name: &'static str,
        latest: i64,
    ) -> Result<ahash::AHashMap<Uuid, (Vec<(u64, Vec<u8>)>, ahash::AHashSet<[u8; 16]>)>, UniError>
    {
        crate::restore::restore(name, self.partition, latest).await
    }

    async fn warmed(&self, name: &'static str) {
        if let Err(_) = self.warmup_tx.send(self.partition) {
            debug!(name, "预热分区通道接收端已关闭");
        }
    }

    async fn write(
        &self,
        name: &'static str,
        agg_id: Uuid,
        com_id: [u8; 16],
        span_id: [u8; 8],
        revision: u64,
        bytes: AlignedVec,
        permit: OwnedSemaphorePermit,
    ) -> bool {
        let partition = self.partition;
        let mut backoff = Duration::from_micros(50);
        let mut record = FutureRecord::to(name)
            .payload(bytes.as_slice())
            .key(agg_id.as_bytes())
            .partition(partition)
            .headers(
                OwnedHeaders::new_with_capacity(4)
                    .insert(Header {
                        key: "com_id",
                        value: Some(&com_id),
                    })
                    .insert(Header {
                        key: "span_id",
                        value: Some(&span_id),
                    })
                    .insert(Header {
                        key: "revision",
                        value: Some(&revision.to_be_bytes()),
                    })
                    .insert(Header {
                        key: "response",
                        value: Some(&[0 as u8]),
                    }),
            );

        loop {
            match self.producer.send_result(record) {
                Ok(fut) => {
                    let unassign_tx = self.unassign_tx.clone();
                    let sp = Span::current();
                    tokio::spawn(async move {
                        match fut.await {
                            Ok(Ok(Delivery {
                                partition,
                                offset,
                                timestamp: _,
                            })) => {
                                drop(permit);
                                info!(name, %agg_id, "事件写入成功");
                                debug!(name, %agg_id, "事件写到分区 {partition} 偏移 {offset}");
                            }
                            Ok(Err((e, _))) => {
                                drop(permit);
                                error!(name, %agg_id, cause = WRITE, "事件写入失败，交出分区：{e}");
                                if let Err(_) = unassign_tx.send(partition) {
                                    debug!(name, "解绑分区通道接收端已关闭");
                                }
                            }
                            Err(_) => (),
                        }
                    }.instrument(sp));
                    return true;
                }
                Err((e @ KafkaError::MessageProduction(RDKafkaErrorCode::QueueFull), rec)) => {
                    error!(name, %agg_id, cause = WRITE, "事件写入失败：{e}");
                    record = rec;
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_millis(50));
                }
                Err((
                    e @ KafkaError::MessageProduction(
                        RDKafkaErrorCode::MessageSizeTooLarge
                        | RDKafkaErrorCode::InvalidArgument
                        | RDKafkaErrorCode::InvalidMessage,
                    ),
                    _,
                )) => {
                    error!(name, %agg_id, cause = WRITE, "事件写入失败：{e}");
                    self.respond(
                        name,
                        agg_id,
                        com_id,
                        span_id,
                        UniResponse::WriteError,
                        permit,
                    )
                    .await;
                    return false;
                }
                Err((e, _)) => {
                    drop(permit);
                    error!(name, %agg_id, cause = WRITE, "事件写入失败，交出分区：{e}");
                    if let Err(_) = self.unassign_tx.send(partition) {
                        debug!(name, "解绑分区通道接收端已关闭");
                    }
                    return false;
                }
            }
        }
    }

    async fn respond(
        &self,
        name: &'static str,
        agg_id: Uuid,
        com_id: [u8; 16],
        span_id: [u8; 8],
        res: UniResponse,
        permit: OwnedSemaphorePermit,
    ) {
        let partition = self.partition;
        let producer = Arc::clone(&self.producer);
        let sp = Span::current();
        tokio::spawn(
            async move {
                super::stream::respond(
                    producer, name, partition, agg_id, com_id, span_id, res, permit,
                )
                .await;
            }
            .instrument(sp),
        );
    }
}
