//! # **unis** 核心库
//!
//!

#![warn(missing_docs)]

#[cfg(feature = "axum")]
mod axum;
#[cfg(feature = "sender")]
mod i18n;
#[cfg(feature = "sender")]
mod request;
mod response;

#[cfg(feature = "subscriber")]
pub mod aggregator;
pub mod app;
#[cfg(feature = "cache")]
pub mod cache;
pub mod config;
pub mod domain;
pub mod errors;
pub mod name;
#[cfg(feature = "postgres")]
pub mod postgres;
#[cfg(feature = "redis")]
pub mod redis;
#[cfg(feature = "sender")]
pub mod sender;
#[cfg(feature = "subscriber")]
pub mod subscriber;

/// # **unis** 宏
pub mod macros {
    pub use unis_macros::*;
}

#[doc(hidden)]
#[cfg(any(test, feature = "test-utils"))]
#[cfg(feature = "axum")]
pub use axum::apply;
#[cfg(feature = "axum")]
pub use axum::{AxumCommand, into, key_middleware};
#[doc(hidden)]
#[cfg(any(test, feature = "test-utils"))]
#[cfg(feature = "sender")]
pub use i18n::validate;
#[cfg(feature = "sender")]
pub use request::{JsonFormat, RkyvFormat, UniKey};
pub use response::UniResponse;

use opentelemetry::{SpanId, TraceFlags, TraceId, trace::SpanContext};
use tracing::Span;
use tracing_opentelemetry::OpenTelemetrySpanExt;

/// 为 Span 链接上下文
pub fn link_context(span: Span, com_id: [u8; 16], span_id: [u8; 8]) -> Span {
    let span_context = SpanContext::new(
        TraceId::from_bytes(com_id),
        SpanId::from_bytes(span_id),
        TraceFlags::default(),
        false,
        Default::default(),
    );
    span.add_link(span_context);
    span
}
