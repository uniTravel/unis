use rdkafka::{
    ClientConfig,
    error::KafkaError,
    message::{Header, OwnedHeaders},
    producer::{FutureProducer, FutureRecord, future_producer::Delivery},
    types::RDKafkaErrorCode,
    util::Timeout,
};
use rkyv::util::AlignedVec;
use std::sync::{Arc, LazyLock};
use tokio::sync::{OwnedSemaphorePermit, mpsc};
use tracing::{Instrument, Span, debug, error, info};
use uuid::Uuid;

use crate::config::subscriber::SubscriberConfig;
use unis::{
    UniResponse,
    diagnose::{UniError, WRITE},
    subscriber,
};

static SHARED_TP: LazyLock<Arc<FutureProducer>> = LazyLock::new(|| {
    let mut config = ClientConfig::new();
    config.set("bootstrap.servers", &SubscriberConfig::get().bootstrap);
    config.set("enable.idempotence", "false");
    Arc::new(config.create().expect("共享的聚合类型生产者创建失败"))
});

pub(crate) struct Stream {
    partition: i32,
    warmup_tx: mpsc::UnboundedSender<i32>,
}

impl Stream {
    pub fn new(partition: i32, warmup_tx: mpsc::UnboundedSender<i32>) -> Self {
        Self {
            partition,
            warmup_tx,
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
        let record = FutureRecord::to(name)
            .payload(bytes.as_slice())
            .key(agg_id.as_bytes())
            .partition(self.partition)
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
        match SHARED_TP.send(record, Timeout::Never).await {
            Ok(Delivery {
                partition,
                offset,
                timestamp: _,
            }) => {
                drop(permit);
                info!(name, %agg_id, "事件写入成功");
                debug!(name, %agg_id, "事件写到分区 {partition} 偏移 {offset}");
                true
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
                false
            }
            Err((e, _)) => {
                drop(permit);
                error!(name, %agg_id, cause = WRITE, "事件写入失败：{e}");
                false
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
        let producer = Arc::clone(&SHARED_TP);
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
