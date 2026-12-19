use std::sync::LazyLock;
use validator::Validate;

static CONFIG: LazyLock<PostgresConfig> = LazyLock::new(|| {
    let cfg = super::get();
    cfg.get::<PostgresConfig>("store")
        .expect("加载聚合读模型存储配置'store'失败")
});

pub fn config() -> &'static PostgresConfig {
    &CONFIG
}

#[derive(Debug, serde::Deserialize, Validate, Clone)]
#[serde(default)]
pub struct PostgresConfig {
    url: String,
}

impl Default for PostgresConfig {
    fn default() -> Self {
        Self {
            url: Default::default(),
        }
    }
}
