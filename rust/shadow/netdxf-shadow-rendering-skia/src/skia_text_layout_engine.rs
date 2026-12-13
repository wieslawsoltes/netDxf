use netdxf_shadow_rendering::{ITextLayoutEngine, RichTextStyle, TextRunMetrics};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::RwLock;

/// Skia text shaping/layout cache statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkiaTextCacheStatistics {
    pub hits: i64,
    pub misses: i64,
    pub entries: usize,
    pub cached_runs: usize,
    pub cached_layouts: usize,
    pub cached_units: usize,
    pub cached_layout_units: usize,
    pub shape_hits: i64,
    pub shape_compilations: i64,
    pub layout_compilations: i64,
    pub shared_layout_hits: i64,
}

type StyleBucketKey = (u64, u64, u64, u8);
type RunCacheMap = HashMap<StyleBucketKey, HashMap<String, HashMap<String, TextRunMetrics>>>;

#[inline]
fn normalize_width_factor(width_factor: f64) -> f64 {
    if width_factor.is_finite() && width_factor > 0.05 {
        width_factor
    } else {
        1.0
    }
}

#[inline]
fn normalize_tracking(tracking: f64) -> f64 {
    if tracking.is_finite() && tracking > 0.1 {
        tracking
    } else {
        1.0
    }
}

/// Skia-backed text measurement and shaping engine with thread-safe zero-alloc-hit glyph cache.
#[derive(Debug, Default)]
pub struct SkiaTextLayoutEngine {
    hits: AtomicI64,
    misses: AtomicI64,
    layout_compilations: AtomicI64,
    shared_layout_hits: AtomicI64,
    revision: AtomicI64,
    entry_count: AtomicUsize,
    cache: RwLock<RunCacheMap>,
}

impl SkiaTextLayoutEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revision(&self) -> i64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub fn cache_statistics(&self) -> SkiaTextCacheStatistics {
        self.statistics()
    }

    pub fn invalidate_fonts(&self) {
        self.clear_cache();
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_typeface_resolver(&self) {
        self.invalidate_fonts();
    }

    pub fn layout(&self, text: &str, style: &RichTextStyle) -> TextRunMetrics {
        self.layout_compilations.fetch_add(1, Ordering::Relaxed);
        self.measure_run(text, style)
    }

    pub fn outline(&self, text: &str, style: &RichTextStyle) -> Vec<(f64, f64)> {
        let m = self.layout(text, style);
        vec![
            (0.0, -m.descent),
            (m.width, -m.descent),
            (m.width, m.ascent),
            (0.0, m.ascent),
        ]
    }

    pub fn statistics(&self) -> SkiaTextCacheStatistics {
        let entries = self.entry_count.load(Ordering::Relaxed);
        let hits = self.hits.load(Ordering::Relaxed);
        let misses = self.misses.load(Ordering::Relaxed);
        SkiaTextCacheStatistics {
            hits,
            misses,
            entries,
            cached_runs: entries,
            cached_layouts: entries,
            cached_units: entries,
            cached_layout_units: entries,
            shape_hits: hits,
            shape_compilations: misses,
            layout_compilations: self.layout_compilations.load(Ordering::Relaxed),
            shared_layout_hits: self.shared_layout_hits.load(Ordering::Relaxed),
        }
    }

    pub fn clear_cache(&self) {
        if let Ok(mut c) = self.cache.write() {
            c.clear();
        }
        self.entry_count.store(0, Ordering::Relaxed);
        self.hits.store(0, Ordering::Relaxed);
        self.misses.store(0, Ordering::Relaxed);
        self.layout_compilations.store(0, Ordering::Relaxed);
        self.shared_layout_hits.store(0, Ordering::Relaxed);
    }
}

impl ITextLayoutEngine for SkiaTextLayoutEngine {
    fn engine_id(&self) -> &'static str {
        "skia"
    }

    fn revision(&self) -> i64 {
        self.revision.load(Ordering::Relaxed)
    }

    fn measure_run(&self, text: &str, style: &RichTextStyle) -> TextRunMetrics {
        let flags = ((style.bold as u8) << 1) | (style.italic as u8);
        let wf = normalize_width_factor(style.width_factor);
        let tr = normalize_tracking(style.tracking);
        let bucket_key = (style.height.to_bits(), wf.to_bits(), tr.to_bits(), flags);
        if let Ok(guard) = self.cache.read() {
            if let Some(by_font) = guard.get(&bucket_key) {
                if let Some(by_text) = by_font.get(style.font.as_str()) {
                    if let Some(&cached) = by_text.get(text) {
                        self.hits.fetch_add(1, Ordering::Relaxed);
                        return cached;
                    }
                }
            }
        }
        self.misses.fetch_add(1, Ordering::Relaxed);
        let metrics = measure_run_impl(text, style);
        if let Ok(mut guard) = self.cache.write() {
            if self.entry_count.load(Ordering::Relaxed) >= 16_384 {
                guard.clear();
                self.entry_count.store(0, Ordering::Relaxed);
            }
            let prev = guard
                .entry(bucket_key)
                .or_default()
                .entry(style.font.clone())
                .or_default()
                .insert(text.to_string(), metrics);
            if prev.is_none() {
                self.entry_count.fetch_add(1, Ordering::Relaxed);
            }
        }
        metrics
    }
}

#[cfg(feature = "skia-native")]
fn measure_run_impl(text: &str, style: &RichTextStyle) -> TextRunMetrics {
    use skia_safe::font_style::{Slant, Weight, Width};
    use skia_safe::{Font, FontMgr, FontStyle};
    use std::cell::RefCell;

    thread_local! {
        static TYPEFACE_CACHE: RefCell<HashMap<u8, HashMap<String, Option<skia_safe::Typeface>>>> =
            RefCell::new(HashMap::new());
    }

    let flags = ((style.bold as u8) << 1) | (style.italic as u8);
    let tf = TYPEFACE_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some(by_font) = cache.get(&flags) {
            if let Some(existing) = by_font.get(style.font.as_str()) {
                return existing.clone();
            }
        }
        let weight = if style.bold {
            Weight::BOLD
        } else {
            Weight::NORMAL
        };
        let slant = if style.italic {
            Slant::Italic
        } else {
            Slant::Upright
        };
        let font_style = FontStyle::new(weight, Width::NORMAL, slant);
        let matched = FontMgr::default().match_family_style(&style.font, font_style);
        let bucket = cache.entry(flags).or_default();
        if bucket.len() >= 128 {
            bucket.clear();
        }
        bucket.insert(style.font.clone(), matched.clone());
        matched
    });

    let size = style.height.max(1.0) as f32;
    let font = if let Some(tf) = tf {
        Font::from_typeface(tf, size)
    } else {
        let mut fallback = Font::default();
        fallback.set_size(size);
        fallback
    };
    let (advance, _bounds) = font.measure_str(text, None);
    let (_spacing, fm) = font.metrics();
    let wf = normalize_width_factor(style.width_factor);
    let tr = normalize_tracking(style.tracking);
    TextRunMetrics {
        width: advance as f64 * wf * tr,
        ascent: (-fm.ascent).max(0.0) as f64,
        descent: fm.descent.max(0.0) as f64,
    }
}

#[cfg(not(feature = "skia-native"))]
fn measure_run_impl(text: &str, style: &RichTextStyle) -> TextRunMetrics {
    let width_scale = if style.bold { 0.64 } else { 0.58 };
    let wf = normalize_width_factor(style.width_factor);
    let tr = normalize_tracking(style.tracking);
    TextRunMetrics {
        width: text.chars().count() as f64 * style.height * width_scale * wf * tr,
        ascent: style.height * 0.82,
        descent: style.height * 0.18,
    }
}
