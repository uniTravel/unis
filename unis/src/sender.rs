//! # **unis** 发送者

pub(crate) mod i18n;
pub(crate) mod request;

pub use request::{JsonFormat, RkyvFormat, UniKey};

use ahash::AHashSet;
use opentelemetry::{
    Context, SpanId, TraceFlags, TraceId,
    trace::{SpanContext, Status, TraceContextExt},
};
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
};
use std::{
    any::TypeId,
    sync::{LazyLock, Mutex},
};
use tokio::sync::{mpsc::error::SendError, oneshot};
use tracing::{error, info, info_span, warn};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use uuid::Uuid;

use crate::{
    UniResponse, app,
    domain::{Aggregate, CommandEnum, EventEnum},
};

/// 发送者特征
pub trait Sender<A, C, E>: Sized + 'static
where
    A: Aggregate + app::Name,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    #[doc(hidden)]
    fn new(ctx: &'static app::Context) -> impl Future<Output = Result<Self, String>>;
    /// 获取聚合名称
    fn name(&self) -> &'static str;
    /// 请求处理回复
    fn send(&self, todo: Todo<A, C, E>) -> Result<(), SendError<Todo<A, C, E>>>;

    /// 发送聚合命令
    fn apply(
        &self,
        UniKey {
            agg_id,
            has_id,
            com_id,
            span_id,
            trace_flags,
        }: UniKey,
        com: C,
    ) -> impl Future<Output = Result<Vec<u8>, UniResponse>> {
        async move {
            let name = self.name();
            if com.ctor() && has_id {
                warn!(name, %agg_id, "创建新聚合的命令不得传入 agg_id");
                return Err(UniResponse::KeyError);
            }

            let (res_tx, res_rx) = oneshot::channel::<Result<Vec<u8>, UniResponse>>();
            let span_context = SpanContext::new(
                TraceId::from_bytes(com_id),
                SpanId::from_bytes(span_id),
                TraceFlags::new(trace_flags),
                true,
                Default::default(),
            );
            let cx = Context::new().with_remote_span_context(span_context);
            let root_span = info_span!("handle_command");
            let _ = root_span.set_parent(cx);
            let cx = root_span.context();
            let cx_clone = cx.clone();
            if let Err(e) = self.send(Todo::Reply {
                agg_id,
                com_id,
                cx,
                com,
                res_tx,
            }) {
                panic!("聚合命令响应处理器已停止工作：{e}");
            }

            let result = res_rx.await;
            let sp = info_span!("respond");
            let _ = sp.set_parent(cx_clone);
            sp.in_scope(|| match result {
                Ok(Ok(res)) => {
                    info!(name, %agg_id, "命令处理成功");
                    Ok(res)
                }
                Ok(Err(e @ UniResponse::SendError)) => {
                    error!(name, %agg_id, "命令处理失败: {e}");
                    root_span.set_status(Status::error("发送命令失败"));
                    Err(UniResponse::SendError)
                }
                Ok(Err(e @ UniResponse::ReadError)) => {
                    error!(name, %agg_id, "命令处理失败: {e}");
                    root_span.set_status(Status::error("加载聚合事件流失败"));
                    Err(UniResponse::ReadError)
                }
                Ok(Err(e @ UniResponse::WriteError)) => {
                    error!(name, %agg_id, "命令处理失败: {e}");
                    root_span.set_status(Status::error("聚合事件持久化失败"));
                    Err(UniResponse::WriteError)
                }
                Ok(Err(e)) => {
                    error!(name, %agg_id, "命令处理失败: {e}");
                    Err(e)
                }
                Err(e) => {
                    error!(name, %agg_id, "命令结果反馈通道意外关闭: {e}");
                    Err(UniResponse::ResponseError)
                }
            })
        }
    }
}

/// 发送者类型集合
pub static TYPES: LazyLock<Mutex<AHashSet<TypeId>>> = LazyLock::new(|| Mutex::new(AHashSet::new()));

/// 命令积压项
pub enum Todo<A, C, E>
where
    A: Aggregate,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
    C: CommandEnum<A = A, E = E>,
    <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
    E: EventEnum<A = A>,
    <E as Archive>::Archived: Deserialize<E, Strategy<Pool, Error>>,
{
    /// 处理回复
    Reply {
        /// 聚合 Id
        agg_id: Uuid,
        /// 命令 Id
        com_id: [u8; 16],
        /// 追踪上下文
        cx: Context,
        /// 命令
        com: C,
        /// 回复通道
        res_tx: oneshot::Sender<Result<Vec<u8>, UniResponse>>,
    },
    /// 处理响应
    Response {
        /// 聚合 Id
        agg_id: Uuid,
        /// 命令 Id
        com_id: [u8; 16],
        /// 响应
        res: Result<Vec<u8>, UniResponse>,
    },
}
