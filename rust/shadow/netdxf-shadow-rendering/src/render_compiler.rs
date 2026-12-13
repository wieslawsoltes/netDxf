#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, Vec3};
#[allow(unused_imports)]
use netdxf_shadow_geometry::{
    CadContour, CadFillRule, CadGeometry, CadGradient, CadOccurrence, CadScene, Curve3,
    CurveSampler, SamplingOptions,
};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RenderCompilerStatistics {
    pub items_compiled: usize,
    pub items_reused: usize,
    pub geometry_compilations: usize,
    pub item_hits: usize,
}

struct CachedItemGroup {
    fingerprint: u64,
    bounds: Bounds2,
    items: Arc<[Arc<RenderItem>]>,
}

/// Compiles a [`CadScene`] into a flat backend-agnostic [`RenderScene`] with entity-level
/// `Arc<RenderItem>` caching across calls.
#[derive(Default)]
pub struct RenderCompiler {
    pub statistics: RenderCompilerStatistics,
    item_cache: HashMap<String, CachedItemGroup>,
    decoration_provider: Option<Arc<dyn ILinetypeDecorationProvider>>,
}

impl fmt::Debug for RenderCompiler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderCompiler")
            .field("statistics", &self.statistics)
            .field("cached_entries", &self.item_cache.len())
            .field("has_decoration_provider", &self.decoration_provider.is_some())
            .finish()
    }
}

impl RenderCompiler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_decoration_provider(
        mut self,
        provider: Arc<dyn ILinetypeDecorationProvider>,
    ) -> Self {
        self.decoration_provider = Some(provider);
        self
    }

    pub fn set_decoration_provider(
        &mut self,
        provider: Option<Arc<dyn ILinetypeDecorationProvider>>,
    ) {
        self.decoration_provider = provider;
    }

    pub fn clear_cache(&mut self) {
        self.item_cache.clear();
    }

    #[inline]
    pub fn cache_statistics(&self) -> RenderCompilerStatistics {
        self.statistics
    }

    pub fn hit_test(scene: &RenderScene, point: Vec3, tolerance: f64) -> Vec<ObjectId> {
        RenderHitTesting::hit_test(scene, point, tolerance)
    }

    pub fn compile(&mut self, scene: &CadScene, options: &RenderCompileOptions) -> RenderScene {
        self.compile_with_text_engine(scene, options, &ApproximateTextLayoutEngine)
    }

    /// Compiles a [`CadScene`] into shared [`Arc<RenderItem>`] entries without cloning cached
    /// item geometry on cache hits.
    pub fn compile_shared_items(
        &mut self,
        scene: &CadScene,
        options: &RenderCompileOptions,
        text_engine: &dyn ITextLayoutEngine,
    ) -> (Vec<Arc<RenderItem>>, Bounds2) {
        let sample_opts = SamplingOptions {
            tolerance: options.curve_tolerance,
            ..Default::default()
        };
        let provider_ref = self.decoration_provider.as_deref();
        let provider_rev = provider_ref.map_or(0, |p| p.revision());
        let lt_plan_opts = LinetypePlanOptions::default();

        let mut items: Vec<Arc<RenderItem>> =
            Vec::with_capacity(scene.occurrences.len().min(options.maximum_items));
        let mut scene_bounds = Bounds2::EMPTY;
        let mut live_keys =
            if self.item_cache.len() > scene.occurrences.len().saturating_mul(2).max(4096) {
                Some(HashSet::with_capacity(scene.occurrences.len()))
            } else {
                None
            };

        for occ in scene.occurrences.iter().take(options.maximum_items) {
            if items.len() >= options.maximum_items {
                break;
            }
            if let Some(ref mut lk) = live_keys {
                lk.insert(occ.key.clone());
            }
            let fp = fingerprint_occurrence(
                occ,
                options.curve_tolerance,
                options.background_argb,
                provider_rev,
                text_engine.engine_id(),
                text_engine.revision(),
            );
            if let Some(cached) = self.item_cache.get(&occ.key) {
                if cached.fingerprint == fp {
                    self.statistics.item_hits += 1;
                    let remaining = options.maximum_items.saturating_sub(items.len());
                    let take_count = cached.items.len().min(remaining);
                    if take_count == cached.items.len() {
                        scene_bounds = scene_bounds.union(cached.bounds);
                        items.extend(cached.items.iter().map(Arc::clone));
                    } else {
                        for ci in cached.items.iter().take(take_count) {
                            scene_bounds = scene_bounds.union(ci.bounds);
                            items.push(Arc::clone(ci));
                        }
                    }
                    self.statistics.items_reused += take_count;
                    continue;
                }
            }

            let mut compiled =
                RenderGeometryCompiler::compile(&occ.geometry, &sample_opts, text_engine);
            // Substitute background-mask sentinel (Wipeout / MText UseBackgroundColor) with active canvas background
            for region in &mut compiled.regions {
                if region.argb == Some(netdxf_shadow_geometry::BACKGROUND_MASK_ARGB) {
                    region.argb = Some(options.background_argb);
                    region.is_background_mask = true;
                }
            }
            self.statistics.geometry_compilations += 1;
            let first_text_idx = occ
                .geometry
                .texts
                .iter()
                .position(|t| !t.content.is_empty());
            let has_extra_texts = first_text_idx.is_some_and(|fi| {
                occ.geometry
                    .texts
                    .iter()
                    .enumerate()
                    .any(|(i, t)| i != fi && !t.content.is_empty())
            });
            let cad_text = first_text_idx.map(|i| occ.geometry.texts[i].clone());
            let first_layout = first_text_idx
                .and_then(|i| compiled.text_layouts.get_mut(i).and_then(Option::take))
                .or_else(|| compiled.text_layout.take());
            let text = cad_text.as_ref().map(|t| t.content.clone());
            let cad_image = occ
                .geometry
                .images
                .first()
                .filter(|img| img.visible)
                .cloned();
            let image = cad_image
                .as_ref()
                .map(|img| img.file_name.clone())
                .filter(|s| !s.is_empty());
            let clips: Vec<RenderClip> = occ
                .clip_polygons
                .iter()
                .enumerate()
                .filter(|(_, poly)| poly.len() >= 3)
                .map(|(idx, poly)| {
                    let mut cb = Bounds2::EMPTY;
                    for &p in poly {
                        cb = cb.include(p);
                    }
                    RenderClip {
                        bounds: cb,
                        polygon: poly.clone(),
                        contours: vec![RenderContour {
                            points: poly.clone(),
                            closed: true,
                        }],
                        inverted: occ.clip_inversions.get(idx).copied().unwrap_or(false),
                    }
                })
                .collect();
            let first_clip = clips.first().cloned();
            let item_bounds = if !compiled.bounds.is_empty() {
                compiled.bounds
            } else {
                occ.bounds
            };
            let base_paint = RenderPaint {
                argb: occ.style.argb,
                lineweight: occ.style.lineweight,
                pattern: (!occ.style.dashes.is_empty()).then(|| StrokePattern {
                    dashes: occ.style.dashes.clone(),
                    phase: 0.0,
                }),
                gradient: None,
            };

            let mut produced: Vec<Arc<RenderItem>> = Vec::with_capacity(1);
            let mut truncated = false;

            // Expand complex linetype text/shape decorations along contours before moving `compiled.contours`
            let remaining_after_primary = options.maximum_items.saturating_sub(items.len() + 1);
            let has_lt_decorations = occ
                .style
                .linetype
                .as_ref()
                .is_some_and(|lt| lt.elements.iter().any(|e| e.decoration.is_some()))
                && !compiled.contours.is_empty()
                && !occ.geometry.filled;
            let lt_decorations = if has_lt_decorations {
                if remaining_after_primary == 0 {
                    truncated = true;
                    Vec::new()
                } else {
                    let probe_limit = remaining_after_primary.saturating_add(1);
                    let expanded = LinetypeRenderCompiler::expand_items(
                        occ,
                        &compiled.contours,
                        &base_paint,
                        &clips,
                        &lt_plan_opts,
                        text_engine,
                        provider_ref,
                        probe_limit,
                    );
                    if expanded.len() > remaining_after_primary {
                        truncated = true;
                    }
                    expanded
                }
            } else {
                Vec::new()
            };

            produced.push(Arc::new(RenderItem {
                key: occ.key.clone(),
                entity: occ.entity.clone(),
                layer: occ.style.layer.clone(),
                insert_path: occ.insert_path.clone(),
                source_to_world: occ.transform,
                paint: base_paint,
                contours: compiled.contours,
                regions: compiled.regions,
                stroke_groups: compiled.strokes,
                filled: occ.geometry.filled,
                text,
                cad_text,
                text_layout: first_layout,
                image,
                cad_image,
                bounds: item_bounds,
                clip: first_clip,
                clips,
                ..Default::default()
            }));

            // Emit sibling RenderItems for multi-text geometries (Tolerance cells, StoredTable cells, etc.)
            if has_extra_texts {
                let first_idx = first_text_idx.unwrap();
                let sibling_clip = produced[0].clip.clone();
                let sibling_clips = produced[0].clips.clone();
                let sibling_argb = produced[0].paint.argb;
                let sibling_lw = produced[0].paint.lineweight;
                for (t_idx, extra_text) in occ.geometry.texts.iter().enumerate() {
                    if t_idx == first_idx || extra_text.content.is_empty() {
                        continue;
                    }
                    if items.len() + produced.len() >= options.maximum_items {
                        truncated = true;
                        break;
                    }
                    let extra_layout = compiled
                        .text_layouts
                        .get_mut(t_idx)
                        .and_then(Option::take);
                    let mut tb = Bounds2::EMPTY;
                    if let Some(ref lay) = extra_layout {
                        if !lay.bounds.is_empty() {
                            let b = lay.bounds;
                            for x in [b.min_x, b.max_x] {
                                for y in [b.min_y, b.max_y] {
                                    tb = tb.include(
                                        extra_text.origin
                                            + extra_text.x_axis * x
                                            + extra_text.y_axis * y,
                                    );
                                }
                            }
                        }
                    }
                    if tb.is_empty() {
                        tb = Bounds2::EMPTY.include(extra_text.origin);
                    }
                    produced.push(Arc::new(RenderItem {
                        key: format!("{}/text/{t_idx}", occ.key),
                        entity: occ.entity.clone(),
                        layer: occ.style.layer.clone(),
                        insert_path: occ.insert_path.clone(),
                        source_to_world: occ.transform,
                        paint: RenderPaint {
                            argb: sibling_argb,
                            lineweight: sibling_lw,
                            pattern: None,
                            gradient: None,
                        },
                        text: Some(extra_text.content.clone()),
                        cad_text: Some(extra_text.clone()),
                        text_layout: extra_layout,
                        bounds: tb,
                        clip: sibling_clip.clone(),
                        clips: sibling_clips.clone(),
                        ..Default::default()
                    }));
                }
            }

            // Append complex linetype decoration items
            for dec_item in lt_decorations {
                if items.len() + produced.len() >= options.maximum_items {
                    truncated = true;
                    break;
                }
                produced.push(Arc::new(dec_item));
            }

            let mut group_bounds = Bounds2::EMPTY;
            for item in &produced {
                group_bounds = group_bounds.union(item.bounds);
            }
            scene_bounds = scene_bounds.union(group_bounds);
            self.statistics.items_compiled += produced.len();
            if !truncated && self.item_cache.len() < 250_000 {
                let shared: Arc<[Arc<RenderItem>]> = Arc::from(produced.as_slice());
                self.item_cache.insert(
                    occ.key.clone(),
                    CachedItemGroup {
                        fingerprint: fp,
                        bounds: group_bounds,
                        items: shared,
                    },
                );
            }
            items.extend(produced);
        }

        if let Some(lk) = live_keys {
            self.item_cache.retain(|k, _| lk.contains(k));
        }

        let bounds = if !scene_bounds.is_empty() {
            scene_bounds
        } else {
            scene.bounds
        };
        (items, bounds)
    }

    pub fn compile_with_text_engine(
        &mut self,
        scene: &CadScene,
        options: &RenderCompileOptions,
        text_engine: &dyn ITextLayoutEngine,
    ) -> RenderScene {
        let (shared_items, bounds) = self.compile_shared_items(scene, options, text_engine);
        let items: Vec<RenderItem> = shared_items
            .into_iter()
            .map(|arc| Arc::try_unwrap(arc).unwrap_or_else(|a| (*a).clone()))
            .collect();
        RenderScene {
            document_id: scene.document_id.clone(),
            revision: scene.revision,
            layout: scene.layout.clone(),
            items,
            diagnostics: Vec::new(),
            bounds,
            scene_generation: next_render_scene_generation(),
        }
    }
}

struct FnvHasher(u64);

impl FnvHasher {
    #[inline]
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    #[inline]
    fn write_u64(&mut self, v: u64) {
        self.0 ^= v;
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }

    #[inline]
    fn write_f64(&mut self, v: f64) {
        self.write_u64(if v == 0.0 { 0 } else { v.to_bits() });
    }

    #[inline]
    fn write_str(&mut self, s: &str) {
        self.write_u64(s.len() as u64);
        for &b in s.as_bytes() {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    #[inline]
    fn write_vec3(&mut self, v: Vec3) {
        self.write_f64(v.x);
        self.write_f64(v.y);
        self.write_f64(v.z);
    }

    fn write_curve(&mut self, c: &Curve3) {
        match c {
            Curve3::Line(l) => {
                self.write_u64(1);
                self.write_vec3(l.a);
                self.write_vec3(l.b);
            }
            Curve3::Ellipse(e) => {
                self.write_u64(2);
                self.write_vec3(e.center);
                self.write_vec3(e.u);
                self.write_vec3(e.v);
                self.write_f64(e.start_angle);
                self.write_f64(e.sweep);
            }
            Curve3::Nurbs(n) => {
                self.write_u64(3);
                self.write_u64(n.degree as u64);
                self.write_u64(n.control_points.len() as u64);
                for &p in &n.control_points {
                    self.write_vec3(p);
                }
                for &w in &n.weights {
                    self.write_f64(w);
                }
                for &k in &n.knots {
                    self.write_f64(k);
                }
            }
            Curve3::WidthBoundary(w) => {
                self.write_u64(4);
                self.write_curve(&w.centerline);
                self.write_f64(w.start_width);
                self.write_f64(w.end_width);
                self.write_f64(w.side);
                self.write_vec3(w.frame.x);
                self.write_vec3(w.frame.y);
                self.write_vec3(w.frame.z);
                self.write_vec3(w.frame.translation);
            }
            Curve3::Reversed(r) => {
                self.write_u64(5);
                self.write_curve(&r.curve);
            }
        }
    }

    fn write_contours(&mut self, contours: &[CadContour]) {
        self.write_u64(contours.len() as u64);
        for c in contours {
            self.write_u64(c.closed as u64);
            self.write_u64(c.restart_linetype_at_curves() as u64);
            self.write_u64(c.curves.len() as u64);
            for curve in &c.curves {
                self.write_curve(curve);
            }
        }
    }

    fn write_geometry(&mut self, g: &CadGeometry) {
        self.write_u64(g.filled as u64);
        self.write_contours(&g.contours);
        self.write_u64(g.regions.len() as u64);
        for r in &g.regions {
            self.write_contours(&r.contours);
            self.write_u64(r.argb.unwrap_or(0) as u64);
            self.write_u64(r.argb.is_some() as u64);
            self.write_u64(r.fill_rule as u64);
            if let Some(ref grad) = r.gradient {
                self.write_u64(1);
                self.write_str(&grad.kind);
                self.write_u64(grad.color1 as u64);
                self.write_u64(grad.color2 as u64);
                self.write_vec3(grad.frame.x);
                self.write_vec3(grad.frame.y);
                self.write_vec3(grad.frame.z);
                self.write_vec3(grad.frame.translation);
                self.write_f64(grad.shift);
            } else {
                self.write_u64(0);
            }
        }
        self.write_u64(g.stroke_groups.len() as u64);
        for sg in &g.stroke_groups {
            self.write_contours(&sg.contours);
            self.write_u64(sg.argb.unwrap_or(0) as u64);
            self.write_u64(sg.argb.is_some() as u64);
        }
        self.write_u64(g.texts.len() as u64);
        for t in &g.texts {
            self.write_str(&t.content);
            self.write_vec3(t.origin);
            self.write_vec3(t.x_axis);
            self.write_vec3(t.y_axis);
            self.write_f64(t.height);
            self.write_f64(t.width);
            self.write_f64(t.width_factor);
            self.write_f64(t.oblique_angle);
            self.write_str(&t.font);
            self.write_str(&t.font_family);
            self.write_str(&t.alignment);
            self.write_u64(t.multiline as u64);
            self.write_f64(t.line_spacing.factor);
            self.write_u64(t.line_spacing.exact as u64);
            self.write_u64(t.has_background_mask as u64);
            self.write_u64(t.has_text_frame as u64);
            self.write_f64(t.background_border_factor);
        }
        self.write_u64(g.images.len() as u64);
        for img in &g.images {
            self.write_str(&img.file_name);
            self.write_u64(img.visible as u64);
            self.write_u64(img.clip_outside as u64);
            self.write_u64(img.brightness as u64);
            self.write_u64(img.contrast as u64);
            self.write_u64(img.fade as u64);
            for &c in &img.corners {
                self.write_vec3(c);
            }
            for &p in &img.clip_polygon {
                self.write_vec3(p);
            }
        }
        self.write_u64(g.points.len() as u64);
        for &p in &g.points {
            self.write_vec3(p);
        }
    }
}

fn fingerprint_occurrence(
    occ: &CadOccurrence,
    curve_tolerance: f64,
    background_argb: u32,
    provider_rev: i64,
    text_engine_id: &str,
    text_engine_rev: i64,
) -> u64 {
    let mut h = FnvHasher::new();
    h.write_f64(curve_tolerance);
    h.write_u64(background_argb as u64);
    h.write_u64(provider_rev as u64);
    h.write_str(text_engine_id);
    h.write_u64(text_engine_rev as u64);
    h.write_str(occ.entity.as_str());
    h.write_u64(occ.insert_path.len() as u64);
    for anc in &occ.insert_path {
        h.write_str(anc.as_str());
    }
    h.write_f64(occ.bounds.min_x);
    h.write_f64(occ.bounds.min_y);
    h.write_f64(occ.bounds.max_x);
    h.write_f64(occ.bounds.max_y);
    h.write_str(&occ.style.layer);
    h.write_u64(occ.style.argb as u64);
    h.write_f64(occ.style.lineweight);
    h.write_u64(occ.style.visible as u64);
    h.write_u64(occ.style.alignment as u64);
    h.write_u64(occ.style.dashes.len() as u64);
    for &d in &occ.style.dashes {
        h.write_f64(d);
    }
    if let Some(ref lt) = occ.style.linetype {
        h.write_u64(1);
        h.write_f64(lt.scale);
        h.write_vec3(lt.normal);
        h.write_u64(lt.elements.len() as u64);
        for el in &lt.elements {
            h.write_f64(el.length);
            if let Some(ref dec) = el.decoration {
                h.write_u64(1);
                h.write_u64(dec.kind as u64);
                h.write_str(&dec.content);
                h.write_str(&dec.resource);
                h.write_str(&dec.big_font);
                h.write_str(&dec.font_family);
                h.write_u64(dec.shape_number as u64);
                h.write_u64(dec.rotation as u64);
                h.write_f64(dec.angle);
                h.write_f64(dec.scale);
                h.write_vec3(dec.offset);
                h.write_f64(dec.style_height);
                h.write_f64(dec.width_factor);
                h.write_f64(dec.oblique_angle);
                h.write_u64(dec.is_backward as u64);
                h.write_u64(dec.is_upside_down as u64);
                h.write_u64(dec.is_vertical as u64);
            } else {
                h.write_u64(0);
            }
        }
    } else {
        h.write_u64(0);
    }
    h.write_vec3(occ.transform.x);
    h.write_vec3(occ.transform.y);
    h.write_vec3(occ.transform.z);
    h.write_vec3(occ.transform.translation);
    h.write_u64(occ.clip_polygons.len() as u64);
    for poly in &occ.clip_polygons {
        h.write_u64(poly.len() as u64);
        for &p in poly {
            h.write_vec3(p);
        }
    }
    for &inv in &occ.clip_inversions {
        h.write_u64(inv as u64);
    }
    h.write_geometry(&occ.geometry);
    h.0
}


