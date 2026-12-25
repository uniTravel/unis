use axum::{Extension, Router, http::StatusCode};
use domain::account::*;
use tokio::sync::OnceCell;
use utoipa::OpenApi;

use unis::{axum::AxumCommand, sender::Sender, sender::UniKey};
use unis_kafka::sender::KafkaSender;

pub(crate) static SVC: OnceCell<KafkaSender<AccountCommand>> = OnceCell::const_new();
fn svc() -> &'static KafkaSender<AccountCommand> {
    SVC.get().expect("发送者未初始化")
}

/// 申请账户
#[utoipa::path(post, path = "/create", request_body = CreateAccount)]
pub async fn create<F>(
    Extension(key): Extension<UniKey>,
    AxumCommand(com, lang, _): AxumCommand<CreateAccount, F>,
) -> Result<Vec<u8>, (StatusCode, String)> {
    let res = svc().apply(key, AccountCommand::Create(com)).await;
    unis::axum::into(res, &lang)
}

/// 审核账户申请
#[utoipa::path(post, path = "/verify", request_body = VerifyAccount)]
pub async fn verify<F>(
    Extension(key): Extension<UniKey>,
    AxumCommand(com, lang, _): AxumCommand<VerifyAccount, F>,
) -> Result<Vec<u8>, (StatusCode, String)> {
    let res = svc().apply(key, AccountCommand::Verify(com)).await;
    unis::axum::into(res, &lang)
}

/// 审批账户申请
#[utoipa::path(post, path = "/approve", request_body = ApproveAccount)]
pub async fn approve<F>(
    Extension(key): Extension<UniKey>,
    AxumCommand(com, lang, _): AxumCommand<ApproveAccount, F>,
) -> Result<Vec<u8>, (StatusCode, String)> {
    let res = svc().apply(key, AccountCommand::Approve(com)).await;
    unis::axum::into(res, &lang)
}

/// 调整账户限额
#[utoipa::path(post, path = "/limit", request_body = LimitAccount)]
pub async fn limit<F>(
    Extension(key): Extension<UniKey>,
    AxumCommand(com, lang, _): AxumCommand<LimitAccount, F>,
) -> Result<Vec<u8>, (StatusCode, String)> {
    let res = svc().apply(key, AccountCommand::Limit(com)).await;
    unis::axum::into(res, &lang)
}

#[derive(OpenApi)]
#[openapi(paths(create, verify, limit, approve))]
pub struct AccountApi;

unis::route_builder!(account, [create, verify, approve, limit]);

pub async fn routes() -> Router {
    Router::new()
        .nest("/rkyv/v1", rkyv_routes())
        .nest("/v1", json_routes())
}
