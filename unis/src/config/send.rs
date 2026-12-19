use config::{Config, File};
use std::path::PathBuf;
use validator::Validate;

/// 发送者聚合配置结构
#[derive(Debug, serde::Deserialize, Validate, Clone)]
#[serde(default)]
pub struct SendConfig {
    /// 是否热点
    pub hotspot: bool,
    /// 缓存刷新间隔， 单位分钟
    pub interval: u64,
    /// 缓存保留时长，单位分钟
    pub retain: u64,
}

impl Default for SendConfig {
    fn default() -> Self {
        Self {
            hotspot: false,
            interval: 5,
            retain: 30,
        }
    }
}

pub(crate) fn i18n_config() -> Config {
    let config_root = std::env::var("UNI_CONFIG_ROOT")
        .map(PathBuf::from)
        .unwrap_or(PathBuf::from("./config"));
    Config::builder()
        .add_source(File::from(config_root.join("i18n")).required(false))
        .build()
        .expect("加载配置失败")
}

/// 加载 Hostname
pub fn load_hostname(cfg: &Config) -> String {
    cfg.get("hostname").expect("加载'hostname'配置失败")
}
