#[cfg(feature = "sender")]
pub(crate) mod sender;
#[cfg(feature = "subscriber")]
pub(crate) mod subscriber;

use tokio::time::Duration;

pub(crate) fn load_bootstrap() -> String {
    unis::config::get()
        .get("bootstrap")
        .expect("加载'bootstrap'配置失败")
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
