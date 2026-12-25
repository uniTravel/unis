use super::errors::UniError;

const CHECK: &str = "check";
const CODE: &str = "code";
const MSG: &str = "msg";
const CACHE: &str = "cache";

/// 问题归因码：发送命令错误
pub const SEND: &str = "send";
/// 问题归因码：写入事件错误
pub const WRITE: &str = "write";
/// 问题归因码：读取流错误
pub const READ: &str = "read";
/// 问题归因码：消息后台错误
pub const BACK: &str = "back";

/// 问题归因特征
pub trait Cause {
    /// 获取问题归因码
    fn code(&self) -> &'static str;
}

impl Cause for UniError {
    fn code(&self) -> &'static str {
        match self {
            UniError::CodeError(_) => CODE,
            UniError::MsgError(_) => MSG,
            UniError::CacheError => CACHE,
            UniError::ReadError(_) => READ,
        }
    }
}

impl Cause for super::CheckError {
    fn code(&self) -> &'static str {
        CHECK
    }
}
