use ahash::{AHashMap, AHashSet};
use rdkafka::{
    ClientConfig, Message, Offset, TopicPartitionList,
    consumer::{BaseConsumer, Consumer},
};
use std::{sync::LazyLock, time::SystemTime};
use tracing::{debug, error};
use uuid::Uuid;

use crate::config::SubscriberConfig;
use unis::{UniResponse, errors::UniError};

static CONFIG: LazyLock<ClientConfig> = LazyLock::new(|| {
    let mut config = ClientConfig::new();
    config
        .set("bootstrap.servers", &SubscriberConfig::get().bootstrap)
        .set("group.id", "agg-reader")
        .set("auto.offset.reset", "earliest")
        .set("enable.auto.commit", "false")
        .set("enable.auto.offset.store", "false")
        .set("isolation.level", "read_committed");
    config
});

pub(crate) async fn restore(
    name: &'static str,
    partition: i32,
    latest: i64,
) -> Result<AHashMap<Uuid, (Vec<(u64, Vec<u8>)>, AHashSet<[u8; 16]>)>, UniError> {
    debug!(name, "开始恢复最近 {latest} 小时的聚合操作记录");
    let cfg_subscriber = SubscriberConfig::get();
    let mut agg_coms: AHashMap<Uuid, (Vec<(u64, Vec<u8>)>, AHashSet<[u8; 16]>)> = AHashMap::new();
    let mut tpl = TopicPartitionList::new();
    let consumer = CONFIG
        .create::<BaseConsumer>()
        .map_err(|e| UniError::ReadError(e.to_string()))?;

    let start_time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|e| UniError::ReadError(e.to_string()))?
        .as_millis() as i64
        - (latest * 60 * 60 * 1000);

    let mut seek_tpl = TopicPartitionList::new();
    seek_tpl
        .add_partition_offset(name, partition, Offset::Offset(start_time))
        .map_err(|e| UniError::ReadError(e.to_string()))?;
    let offset = if let Some(tp) = consumer
        .offsets_for_times(seek_tpl, cfg_subscriber.timeout)
        .map_err(|e| UniError::ReadError(e.to_string()))?
        .elements()
        .first()
    {
        match tp.offset() {
            Offset::Offset(o) => {
                debug!(name, "分区 {partition}：起始消费偏移 {o}");
                Offset::Offset(o)
            }
            Offset::End => {
                debug!(
                    name,
                    "分区 {partition}: 时间戳在最晚消息之后，从最新位置消费"
                );
                Offset::End
            }
            Offset::Beginning => {
                debug!(name, "分区 {partition}: 时间戳在最早消息之前，从开始消费");
                Offset::Beginning
            }
            Offset::Stored => {
                debug!(name, "分区 {partition}: 使用存储的偏移");
                Offset::Stored
            }
            Offset::Invalid => {
                debug!(name, "分区 {partition}: 无效偏移，从开始消费");
                Offset::Beginning
            }
            Offset::OffsetTail(c) => {
                debug!(name, "分区 {partition}: 回溯 {c} 条消息");
                Offset::OffsetTail(c)
            }
        }
    } else {
        debug!(name, "分区 {partition}: 未取得偏移，从最新位置消费");
        Offset::End
    };

    tpl.add_partition_offset(name, partition, offset)
        .map_err(|e| UniError::ReadError(e.to_string()))?;
    let (low, high) = consumer
        .fetch_watermarks(name, partition, cfg_subscriber.timeout)
        .map_err(|e| UniError::ReadError(e.to_string()))?;
    debug!(name, "分区 {partition} 水位：{low} ~ {high}");

    consumer
        .assign(&tpl)
        .map_err(|e| UniError::ReadError(e.to_string()))?;

    debug!(name, "开始读取事件流数据");
    loop {
        match consumer.poll(cfg_subscriber.timeout) {
            Some(Ok(msg)) => {
                let agg_id = crate::get_agg_key(&msg)?;
                let headers = msg.headers().ok_or("消息头不存在")?;
                let res = crate::get_response(headers)?;

                if res == UniResponse::Success {
                    let com_id = crate::get_com_id(headers)?;
                    let revision = crate::get_revision(headers)?;
                    let evt_data = msg.payload().ok_or("消息体不存在")?.to_vec();
                    if let Some((evts, coms)) = agg_coms.get_mut(&agg_id) {
                        evts.push((revision, evt_data));
                        coms.insert(com_id);
                    } else {
                        let mut coms = AHashSet::new();
                        coms.insert(com_id);
                        agg_coms.insert(agg_id, (vec![(revision, evt_data)], coms));
                    }
                }

                debug!(name, %agg_id, "分区 {partition}：偏移 {} 读到聚合", msg.offset());
                if msg.offset() + 1 == high {
                    debug!(name, "分区 {partition} 消费到高水位");
                    break;
                }
            }
            Some(Err(e)) => {
                error!(name, "事件流数据错误：{e}");
                return Err(UniError::ReadError(e.to_string()));
            }
            None => {
                break;
            }
        }
    }
    debug!(name, "结束事件流数据读取");
    Ok(agg_coms)
}
