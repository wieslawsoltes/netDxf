#![forbid(unsafe_code)]

//! ProGPU rendering engine backend for `netDxf.Shadow`.
//!
//! Provides full API and behavioral parity alongside `netdxf-shadow-rendering-skia`:
//! - [`ProGpuRenderBackend`] implementing [`netdxf_shadow_rendering::IRenderBackend`] and
//!   [`netdxf_shadow_rendering::IRasterRenderBackend`]
//! - [`ProGpuSceneBatch`] compiling a [`netdxf_shadow_rendering::RenderScene`] into
//!   GPU-friendly stroke, fill, analytic-dot, and text batches with automatic viewport
//!   clipping for oversized filled regions (staying strictly within ProGPU's 4092px path
//!   coverage atlas limit)
//! - [`ProGpuTextLayoutEngine`] implementing [`netdxf_shadow_rendering::ITextLayoutEngine`]
//!   with a bounded run metrics cache

pub mod progpu_render_backend;
pub mod progpu_text_layout_engine;

pub use progpu_render_backend::{
    clip_polygon_to_rect, clip_polygon_to_rect_into, IProGpuImageResolver,
    IVersionedProGpuImageResolver, ProGpuBatchStatistics, ProGpuDotInstance, ProGpuFillBatch,
    ProGpuRenderBackend, ProGpuSceneBatch, ProGpuStrokeBatch, ProGpuTextRuleBatch,
    ProGpuTextRunBatch, ScreenClipPolygon, PROGPU_MAX_PATH_RASTER_EXTENT,
};
pub use progpu_text_layout_engine::{ProGpuTextCacheStatistics, ProGpuTextLayoutEngine};
