#[cfg(test)]
mod tests;

mod account;
mod transaction;

use axum::{Router, http::StatusCode, routing::get};
use opentelemetry::trace::TracerProvider;
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_otlp::{LogExporter, SpanExporter};
use opentelemetry_sdk::{
    Resource,
    logs::SdkLoggerProvider,
    trace::{Sampler, SdkTracerProvider},
};
use std::sync::OnceLock;
use tracing::level_filters::LevelFilter;
use tracing_appender::non_blocking;
use tracing_subscriber::{EnvFilter, Layer, Registry, layer::SubscriberExt};
use utoipa::OpenApi;
use utoipa_scalar::{Scalar, Servable};

use unis_kafka::sender;

fn get_resource() -> Resource {
    static RESOURCE: OnceLock<Resource> = OnceLock::new();
    RESOURCE
        .get_or_init(|| Resource::builder().with_service_name("bank").build())
        .clone()
}

fn init_logger() -> SdkLoggerProvider {
    let exporter = LogExporter::builder().build().expect("创建日志导出器失败");
    SdkLoggerProvider::builder()
        .with_resource(get_resource())
        .with_batch_exporter(exporter)
        .build()
}

fn init_tracer() -> SdkTracerProvider {
    let exporter = SpanExporter::builder().build().expect("创建追踪导出器失败");
    SdkTracerProvider::builder()
        .with_resource(get_resource())
        .with_sampler(Sampler::AlwaysOn)
        .with_batch_exporter(exporter)
        .build()
}

#[derive(OpenApi)]
#[openapi(
    info(title = "账户管理"),
    nest(
        (path = "/v1/account", api = account::AccountApi),
        (path = "/v1/transaction", api = transaction::TransactionApi)
    )
)]
struct ApiDoc;

#[tokio::main]
async fn main() {
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let (non_blocking, _guard) = non_blocking(std::io::stdout());
    let fmt_layer = tracing_subscriber::fmt::layer()
        .with_writer(non_blocking)
        .with_target(false)
        .pretty()
        .with_filter(LevelFilter::INFO);
    let logger_provider = init_logger();
    let logger_layer = OpenTelemetryTracingBridge::new(&logger_provider);
    let tracer_provider = init_tracer();
    let tracer_layer =
        tracing_opentelemetry::layer().with_tracer(tracer_provider.tracer("bank-sender"));
    let subscriber = Registry::default()
        .with(env_filter)
        .with(tracer_layer)
        .with(logger_layer)
        .with(fmt_layer);
    tracing::subscriber::set_global_default(subscriber).expect("设置全局追踪订阅者失败");

    let app = sender::app();
    let router = Router::new()
        .route("/health", get(|| async { StatusCode::OK }))
        .route(
            "/ready",
            get(|| async {
                if app.ready() {
                    StatusCode::OK
                } else {
                    StatusCode::SERVICE_UNAVAILABLE
                }
            }),
        )
        .merge(account::routes().await)
        .merge(transaction::routes().await)
        .merge(Scalar::with_url("/", ApiDoc::openapi()));
    app.sender(&account::SVC);
    app.sender(&transaction::SVC);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:7000").await.unwrap();
    let _ = axum::serve(listener, router)
        .with_graceful_shutdown(app.all_done())
        .await;
    let _ = logger_provider.shutdown();
    let _ = tracer_provider.shutdown();
}
