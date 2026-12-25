use thiserror::Error;

/// 命令数据验证错误
#[derive(Debug, Error)]
#[error("{0}")]
pub struct CheckError(pub &'static str);

/// **unis** 错误枚举
#[derive(Debug, Error)]
pub enum UniError {
    /// 序列化错误
    #[error(transparent)]
    CodeError(#[from] rkyv::rancor::Error),
    /// 缓存错误
    #[error("缓存错误")]
    CacheError,
    /// 消息处理错误
    #[error("消息处理错误：{0}")]
    MsgError(String),
    /// 读取流错误
    #[error("读取流错误：{0}")]
    ReadError(String),
}

impl From<&str> for UniError {
    #[inline(always)]
    fn from(value: &str) -> Self {
        UniError::MsgError(value.to_owned())
    }
}

impl From<String> for UniError {
    #[inline(always)]
    fn from(value: String) -> Self {
        UniError::MsgError(value)
    }
}
