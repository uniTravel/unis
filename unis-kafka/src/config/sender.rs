use std::{collections::HashMap, sync::LazyLock};
use tokio::time::Duration;

use unis::config::{self, NamedConfig};

fn load_sender() -> SenderConfig {
    let cfg = config::get();
    let name = config::load_name(cfg);
    let hostname = config::load_hostname(cfg);
    let bootstrap = super::load_bootstrap();
    let timeout = super::load_timeout(cfg);
    let sender = config::load_named_config(cfg, "sender");
    let tc = config::load_named_setting(cfg, "tc");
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

#[derive(Debug, Clone)]
pub struct SenderConfig {
    pub name: String,
    pub hostname: String,
    pub bootstrap: String,
    pub timeout: Duration,
    pub sender: NamedConfig<config::SendConfig>,
    pub tc: HashMap<String, HashMap<String, String>>,
    pub cp: HashMap<String, String>,
}

static SENDER: LazyLock<SenderConfig> = LazyLock::new(|| load_sender());

impl SenderConfig {
    #[inline(always)]
    pub fn get() -> &'static Self {
        &SENDER
    }
}
