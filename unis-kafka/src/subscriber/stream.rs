use rdkafka::{
    message::{Header, OwnedHeaders},
    producer::{FutureProducer, FutureRecord, future_producer::Delivery},
    util::Timeout,
};
use std::sync::Arc;
use tokio::sync::OwnedSemaphorePermit;
use tracing::{debug, error, info};
use uuid::Uuid;

use unis::{UniResponse, diagnose::WRITE};

pub async fn respond(
    producer: Arc<FutureProducer>,
    name: &'static str,
    partition: i32,
    agg_id: Uuid,
    com_id: [u8; 16],
    span_id: [u8; 8],
    res: UniResponse,
    permit: OwnedSemaphorePermit,
) {
    let evt = res.to_string();
    let record = FutureRecord::to(name)
        .payload(evt.as_bytes())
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
                    value: Some(&u64::MAX.to_be_bytes()),
                })
                .insert(Header {
                    key: "response",
                    value: Some(&res.to_bytes()),
                }),
        );

    match producer.send(record, Timeout::Never).await {
        Ok(Delivery {
            partition,
            offset,
            timestamp: _,
        }) => {
            drop(permit);
            info!(name, %agg_id, "成功反馈'{evt}'");
            debug!(name, %agg_id, "反馈写到分区 {partition} 偏移 {offset}");
        }
        Err((e, _)) => {
            drop(permit);
            error!(name, %agg_id, cause = WRITE, "未能反馈'{evt}'：{e}");
        }
    }
}
