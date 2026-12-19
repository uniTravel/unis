use std::sync::LazyLock;
use validator::Validate;

static CONFIG: LazyLock<ValkeyConfig> = LazyLock::new(|| {
    let cfg = super::get();
    cfg.get::<ValkeyConfig>("cache")
        .expect("加载聚合读模型缓存配置'cache'失败")
});

pub fn config() -> &'static ValkeyConfig {
    &CONFIG
}

pub fn url() -> &'static str {
    &CONFIG.url
}

#[derive(Debug, serde::Deserialize, Validate, Clone)]
#[serde(default)]
pub struct ValkeyConfig {
    pub url: String,
}

impl Default for ValkeyConfig {
    fn default() -> Self {
        Self {
            url: Default::default(),
        }
    }
}
