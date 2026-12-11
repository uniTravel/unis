//! # **unis** 缓存管理
//!
//!

use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
};
use uuid::Uuid;

use crate::{
    app,
    domain::{Aggregate, EventEnum},
    errors::UniError,
    name::Name,
};

/// 缓存器特征
pub trait Cache<A, E>: 'static
where
    A: Aggregate + Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    #[doc(hidden)]
    fn launch(ctx: &'static app::Context) -> impl Future<Output = Result<(), String>>;
}

/// 事件消息结构
pub struct Evt<E>
where
    E: EventEnum,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    /// 聚合 Id
    pub agg_id: Uuid,
    /// 聚合版本
    pub revision: u64,
    /// 事件数据
    pub evt: E,
}

pub(crate) async fn load<A>(agg_id: Uuid) -> Result<A, UniError>
where
    A: Aggregate,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
{
    match crate::redis::load(agg_id).await {
        Ok(agg) => Ok(agg),
        Err(r) => match crate::postgres::load(agg_id).await {
            Ok(agg) => Ok(agg),
            Err(p) => Err(UniError::CacheError(format!("{}, {}", r, p))),
        },
    }
}

// /// 缓存器结构
// pub struct Cache<A, E>
// where
//     A: Aggregate + Name,
//     <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
//     E: EventEnum<A = A>,
//     <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
// {
//     _marker: PhantomData<E>,
// }

// impl<A, E> Cache<A, E>
// where
//     A: Aggregate + Name,
//     <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
//     E: EventEnum<A = A>,
//     <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
// {
//     /// 启动缓存器
//     pub async fn launch(name: &'static str, mut rx: UnboundedReceiver<Evt<E>>, ready: Arc<Notify>) {
//         let mut caches: AHashMap<Uuid, A> = AHashMap::new();
//         let capacity = 500;
//         let mut batch = AHashSet::with_capacity(capacity);
//         let mut last_flush = Instant::now();
//         let mut interval = tokio::time::interval(Duration::from_millis(1));
//         interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
//         let mut count: usize = 0;
//         let threshold = capacity - 1;

//         info!(name, "缓存器准备就绪");

//         ready.notify_one();
//         loop {
//             tokio::select! {
//                 biased;
//                 _ = interval.tick() => {
//                     if !batch.is_empty() && last_flush.elapsed() > Duration::from_millis(5) {
//                         debug!("触及提交间隔阈值，提交聚合批量缓存");
//                         cache_batch().await;
//                         debug!("结束聚合主题批量创建");
//                         last_flush = Instant::now();
//                         count = 0;
//                     }
//                 }
//                 data = rx.recv() => match data {
//                     Some( Evt { agg_id, com_id, span_id, offset, evt }) => {
//                         debug!(name, %agg_id, "收到聚合缓存任务");
//                         // let sp = link_context(info_span!("project"), com_id, span_id);
//                         let mut agg = load(agg_id).await.unwrap();
//                         evt.replay(&mut agg, offset);
//                         batch.insert(agg_id);
//                         // batch.push((sp, agg));

//                         if count == threshold {
//                             debug!("触及提交计数阈值，提交聚合批量缓存");
//                             cache_batch().await;
//                             last_flush = Instant::now();
//                             count = 0;
//                         } else {
//                             count += 1;
//                         }
//                     }
//                     None => {
//                         info!(name, "发送端已关闭，缓存器稍后将停止工作");
//                         break;
//                     }
//                 }
//             }
//         }
//     }
// }

async fn cache_batch() {
    // let mut pipe = redis::pipe();
    // let mut topics = Vec::new();
    // let tns: Vec<String> = batch.drain(..).collect();

    // for topic in &tns {
    //     let topic = NewTopic::new(
    //         &topic,
    //         1,
    //         TopicReplication::Fixed(SubscriberConfig::get().replicas),
    //     )
    //     .set("retention.ms", "-1");
    //     topics.push(topic);
    // }

    // debug!("开始聚合主题批量创建");
    // if let Err(e) = ADMIN.create_topics(&topics, &OPTS).await {
    //     error!("批量创建聚合主题失败: {e}");
    // }
}

// static CACHE_TX: OnceCell<mpsc::UnboundedSender<AggCache>> = OnceCell::const_new();
// pub(crate) async fn cache_tx() -> mpsc::UnboundedSender<AggCache> {
//     CACHE_TX
//         .get_or_init(|| async {
//             let (cache_tx, cache_rx) = mpsc::unbounded_channel::<AggCache>();

//             #[cfg(any(test, feature = "test-utils"))]
//             let ctx = crate::app::test_context();

//             #[cfg(not(any(test, feature = "test-utils")))]
//             let ctx = crate::app::context().await;

//             ctx.spawn_notify(move |ready, notify| cache_writer(cache_rx, ready, notify))
//                 .await;

//             cache_tx
//         })
//         .await
//         .clone()
// }

// async fn cache_writer(
//     mut cache_rx: mpsc::UnboundedReceiver<AggCache>,
//     ready: Arc<Notify>,
//     notify: Arc<Notify>,
// ) {
//     info!("启动缓存写入");
//     let capacity = 500;
//     let mut batch = Vec::with_capacity(capacity);
//     let mut last_flush = Instant::now();
//     let mut interval = tokio::time::interval(Duration::from_millis(1));
//     let mut count: usize = 0;
//     let threshold = capacity - 1;

//     let notified = notify.notified();
//     tokio::pin!(notified);
//     ready.notify_one();
//     loop {
//         tokio::select! {
//             biased;
//             _ = &mut notified => {
//                 info!("收到关闭信号，开始优雅退出");
//                 if !batch.is_empty() {
//                     info!("优雅退出，提交聚合主题批量创建");
//                     cache_batch().await;
//                 }
//                 break;
//             }
//             _ = interval.tick() => {
//                 if !batch.is_empty() && last_flush.elapsed() > Duration::from_millis(5) {
//                     debug!("触及提交间隔阈值，提交聚合主题批量创建");
//                     cache_batch().await;
//                     debug!("结束聚合主题批量创建");
//                     last_flush = Instant::now();
//                     count = 0;
//                 }
//             }
//             data = cache_rx.recv() => {
//                 match data {
//                     Some(AggCache { agg_id, data, revision, typ }) => {
//                         debug!(%typ, %agg_id, "收到聚合主题创建任务");
//                         batch.push("super::topic_agg(topic, agg_id)");

//                         if count == threshold {
//                             debug!("触及提交计数阈值，提交聚合主题批量创建");
//                             cache_batch().await;
//                             last_flush = Instant::now();
//                             count = 0;
//                         } else {
//                             count += 1;
//                         }
//                     }
//                     None => {
//                         info!("发送端均已关闭，开始优雅退出");
//                         if !batch.is_empty() {
//                             info!("优雅退出，提交聚合主题批量创建");
//                             cache_batch().await;
//                         }
//                         break;
//                     }
//                 }
//             }
//         }
//     }
// }
