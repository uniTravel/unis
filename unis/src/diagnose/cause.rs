use super::errors::UniError;

const DUPLICATE: &str = "duplicate";
const CHECK: &str = "check";
const CODE: &str = "code";
const MSG: &str = "msg";
const SEND: &str = "send";
const CACHE: &str = "cache";

/// 问题归因码：写入流错误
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
            UniError::Duplicate => DUPLICATE,
            UniError::CheckError(_) => CHECK,
            UniError::CodeError(_) => CODE,
            UniError::MsgError(_) => MSG,
            UniError::WriteError(_) => WRITE,
            UniError::ReadError(_) => READ,
            UniError::SendError(_) => SEND,
            UniError::CacheError => CACHE,
        }
    }
}
