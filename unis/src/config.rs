//! # **unis** 核心配置
//!
//!

#[cfg(feature = "sender")]
mod send;
#[cfg(feature = "subscriber")]
mod subscribe;

pub(crate) mod postgres;
pub(crate) mod valkey;

#[cfg(feature = "sender")]
pub(crate) use send::i18n_config;

#[cfg(feature = "sender")]
pub use send::SendConfig;
#[cfg(feature = "sender")]
pub use send::load_hostname;
#[cfg(feature = "subscriber")]
pub use subscribe::SubscribeConfig;

use config::{Config, Environment, File};
use serde::de::DeserializeOwned;
use std::sync::LazyLock;
use std::{collections::HashMap, fmt::Debug, path::PathBuf};
use validator::Validate;

/// 命名配置结构
#[derive(Debug, Clone)]
pub struct NamedConfig<T> {
    configs: HashMap<String, T>,
}

impl<T> NamedConfig<T>
where
    T: DeserializeOwned + Validate + Clone + Send + Sync + Default + 'static,
{
    /// 获取命名配置
    pub fn get(&'static self, name: &str) -> &'static T {
        self.configs.get(name).expect("命名配置不存在")
    }
}

static CONFIG: LazyLock<Config> = LazyLock::new(|| {
    let config_root = std::env::var("UNI_CONFIG_ROOT")
        .map(PathBuf::from)
        .unwrap_or(PathBuf::from("./config"));
    let env = std::env::var("UNI_ENV").unwrap_or("dev".to_owned());
    Config::builder()
        .add_source(File::from(config_root.join("default")).required(false))
        .add_source(File::from(config_root.join(env)).required(false))
        .add_source(
            Environment::with_prefix("UNI")
                .separator("__")
                .list_separator(","),
        )
        .build()
        .expect("加载配置失败")
});

/// 获取应用配置
pub fn get() -> &'static Config {
    &CONFIG
}

/// 加载产品名称
pub fn load_name(cfg: &Config) -> String {
    match cfg.get::<String>("name") {
        Ok(name) => {
            let len = name.chars().count();
            if len < 2 || len > 10 {
                panic!("长度应介于 2 到 10 之间");
            }
            if !name.chars().all(|c| c.is_ascii_alphabetic()) {
                panic!("应为 ASCII 字母");
            }
            crate::app::NAME.set(name.clone()).expect("名称赋值失败");
            name
        }
        Err(e) => {
            panic!("加载'name'配置失败：{e}");
        }
    }
}

/// 加载配置到命名配置结构
pub fn load_named_config<T>(config: &Config, section: &str) -> NamedConfig<T>
where
    T: DeserializeOwned + Validate + Clone + Default,
{
    let configs = config
        .get::<HashMap<String, T>>(section)
        .expect("加载命名配置'{section}'失败");

    for (key, cfg) in &configs {
        if let Err(e) = cfg.validate() {
            panic!("[{section}.{key}]命名配置验证失败：{e}");
        }
    }

    NamedConfig { configs }
}

/// 加载命名配置
pub fn load_named_setting(
    config: &Config,
    section: &str,
) -> HashMap<String, HashMap<String, String>> {
    let mut result = HashMap::new();
    let input = config
        .get::<HashMap<String, config::Value>>(section)
        .unwrap_or(HashMap::new());

    for (section, value) in input {
        let map = value
            .try_deserialize::<HashMap<String, String>>()
            .expect("加载命名配置'{section}'失败");
        result.insert(section, map);
    }

    result
}
