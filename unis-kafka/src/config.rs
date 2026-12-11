use std::{collections::HashMap, sync::LazyLock};
use tokio::time::Duration;
use unis::config::{self, NamedConfig, SendConfig, SubscribeConfig};

fn load_bootstrap(cfg: &::config::Config) -> String {
    cfg.get("bootstrap").expect("加载'bootstrap'配置失败")
}

fn load_group(cfg: &::config::Config) -> String {
    cfg.get("group").expect("加载'group'配置失败")
}

fn load_timeout(cfg: &::config::Config) -> Duration {
    match cfg.get("timeout") {
        Ok(t) => Duration::from_secs(t),
        Err(_) => Duration::from_secs(15),
    }
}

#[cfg(feature = "subscriber")]
fn load_subscriber() -> SubscriberConfig {
    let cfg = config::build_config();
    let name = config::load_name(&cfg);
    let bootstrap = load_bootstrap(&cfg);
    let replicas = cfg.get("replicas").unwrap_or(3);
    let aggs = cfg.get("aggs").unwrap_or(16);
    let timeout = load_timeout(&cfg);
    let subscriber = config::load_named_config(&cfg, "subscriber");
    let cc = config::load_named_setting(&cfg, "cc");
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

#[cfg(feature = "sender")]
fn load_sender() -> SenderConfig {
    let cfg = config::build_config();
    let name = config::load_name(&cfg);
    let hostname = config::load_hostname(&cfg);
    let bootstrap = load_bootstrap(&cfg);
    let timeout = load_timeout(&cfg);
    let sender = config::load_named_config(&cfg, "sender");
    let tc = config::load_named_setting(&cfg, "tc");
    let cp = cfg
        .get::<HashMap<String, String>>("cp")
        .expect("加载聚合命令生产者配置失败");
    SenderConfig {
        name,
        hostname,
        bootstrap,
        timeout,
        sender,
        tc,
        cp,
    }
}

#[cfg(feature = "cache")]
fn load_cache() -> CacheConfig {
    let cfg = config::build_config();
    let name = config::load_name(&cfg);
    let bootstrap = load_bootstrap(&cfg);
    let group = load_group(&cfg);
    CacheConfig {
        name,
        bootstrap,
        group,
    }
}

#[cfg(feature = "subscriber")]
#[derive(Debug, Clone)]
pub struct SubscriberConfig {
    pub name: String,
    pub bootstrap: String,
    pub replicas: i32,
    pub aggs: usize,
    pub timeout: Duration,
    pub subscriber: NamedConfig<SubscribeConfig>,
    pub cc: HashMap<String, HashMap<String, String>>,
    pub tp: HashMap<String, String>,
}

#[cfg(feature = "subscriber")]
static SUBSCRIBER: LazyLock<SubscriberConfig> = LazyLock::new(|| load_subscriber());

#[cfg(feature = "subscriber")]
impl SubscriberConfig {
    #[inline(always)]
    pub fn get() -> &'static Self {
        &SUBSCRIBER
    }
}

#[cfg(feature = "sender")]
#[derive(Debug, Clone)]
pub struct SenderConfig {
    pub name: String,
    pub hostname: String,
    pub bootstrap: String,
    pub timeout: Duration,
    pub sender: NamedConfig<SendConfig>,
    pub tc: HashMap<String, HashMap<String, String>>,
    pub cp: HashMap<String, String>,
}

#[cfg(feature = "sender")]
static SENDER: LazyLock<SenderConfig> = LazyLock::new(|| load_sender());

#[cfg(feature = "sender")]
impl SenderConfig {
    #[inline(always)]
    pub fn get() -> &'static Self {
        &SENDER
    }
}

#[cfg(feature = "cache")]
#[derive(Debug, Clone)]
pub struct CacheConfig {
    pub name: String,
    pub bootstrap: String,
    pub group: String,
}

#[cfg(feature = "cache")]
static CACHE: LazyLock<CacheConfig> = LazyLock::new(|| load_cache());

impl CacheConfig {
    #[inline(always)]
    pub fn get() -> &'static Self {
        &CACHE
    }
}
