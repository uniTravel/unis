use std::{collections::HashMap, sync::LazyLock};
use tokio::time::Duration;

use unis::config::{self, NamedConfig};

fn load_subscriber() -> SubscriberConfig {
    let cfg = config::get();
    let name = config::load_name(cfg);
    let bootstrap = super::load_bootstrap();
    let replicas = cfg.get("replicas").unwrap_or(3);
    let aggs = cfg.get("aggs").unwrap_or(16);
    let timeout = super::load_timeout(cfg);
    let subscriber = config::load_named_config(cfg, "subscriber");
    let cc = config::load_named_setting(cfg, "cc");
    let tp = cfg
        .get::<HashMap<String, String>>("tp")
        .expect("加载聚合类型生产者配置失败");
    SubscriberConfig {
        name,
        bootstrap,
        replicas,
        aggs,
        timeout,
        subscriber,
        cc,
        tp,
    }
}

#[derive(Debug, Clone)]
pub struct SubscriberConfig {
    pub name: String,
    pub bootstrap: String,
    pub replicas: i32,
    pub aggs: usize,
    pub timeout: Duration,
    pub subscriber: NamedConfig<config::SubscribeConfig>,
    pub cc: HashMap<String, HashMap<String, String>>,
    pub tp: HashMap<String, String>,
}

static SUBSCRIBER: LazyLock<SubscriberConfig> = LazyLock::new(|| load_subscriber());

#[cfg(feature = "subscriber")]
impl SubscriberConfig {
    #[inline(always)]
    pub fn get() -> &'static Self {
        &SUBSCRIBER
    }
}
