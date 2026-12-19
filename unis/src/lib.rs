//! # **unis** 核心库
//!
//!

#![warn(missing_docs)]

mod response;

pub mod app;
#[cfg(feature = "axum")]
pub mod axum;
pub mod config;
pub mod diagnose;
pub mod domain;
#[cfg(feature = "reader")]
pub mod reader;
#[cfg(feature = "sender")]
pub mod sender;
#[cfg(feature = "subscriber")]
pub mod subscriber;

/// # **unis** 宏
pub mod macros {
    pub use unis_macros::*;
}

pub use response::UniResponse;

#[doc(hidden)]
#[cfg(any(test, feature = "test-utils"))]
#[cfg(feature = "axum")]
pub use axum::apply;
#[doc(hidden)]
#[cfg(any(test, feature = "test-utils"))]
#[cfg(feature = "sender")]
pub use sender::i18n::validate;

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
