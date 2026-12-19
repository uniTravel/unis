use validator::Validate;

/// 订阅者聚合配置结构
#[derive(Debug, serde::Deserialize, Validate, Clone)]
#[serde(default)]
pub struct SubscribeConfig {
    /// 是否热点
    pub hotspot: bool,
    /// 缓存刷新间隔，单位分钟
    pub interval: u64,
    /// 缓存容量下限
    pub low: usize,
    /// 缓存容量上限
    pub high: usize,
    /// 聚合分区通道容量
    pub buffer: usize,
    /// 聚合分区信号量
    pub sems: usize,
    /// 缓存保留时长，单位小时，应大于 4
    #[validate(range(min = 4, message = "缓存保留时长不得低于 4 小时"))]
    pub retain: u64,
}

impl Default for SubscribeConfig {
    fn default() -> Self {
        Self {
            hotspot: false,
            interval: 30,
            low: 200,
            high: 20000,
            buffer: 1024,
            sems: 1024,
            retain: 2 * 24,
        }
    }
}
