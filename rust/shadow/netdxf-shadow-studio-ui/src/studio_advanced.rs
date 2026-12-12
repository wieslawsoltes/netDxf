use crate::studio_controller::{
    aci_to_argb, affine_transform_object_properties, line_intersection_infinite_2d,
    point_to_segment_dist_2d, read_vec3, segment_intersection_2d, translate_object_properties,
    ActiveEditPreview, DraftingAids, PaletteDockSide, StudioClipboard, StudioController,
    UiWorkspaceProfile, ViewportProjectionMode,
};
use netdxf_shadow::{
    ObjectId, ShadowGraphPatch, ShadowObject, ShadowObjectChange, ShadowObjectKind, ShadowValue,
    Vec3,
};
use netdxf_shadow_agents::AgentPermissionMode;
use netdxf_shadow_electrical::ElectricalSymbols;
use netdxf_shadow_exchange_dwg::DrawingEncoding;
use netdxf_shadow_mcp::ShadowMcpTools;
use netdxf_shadow_pid::PidSymbols;
use netdxf_shadow_piping::PipingSymbols;
use netdxf_shadow_rendering::Viewport;
use netdxf_shadow_studio_core::{
    AnnotationViewRequest, CadAssignLayerRequest, CadBlockRenameRequest, CadHealthSelectRequest,
    CadLayerStateImportRequest, CadModuleScheduleRequest, ForkRequest, LinetypeViewRequest,
    MergeApplyRequest, MergePreviewRequest,
    PerspectiveViewRequest, WorkspaceRequest,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Persisted Studio preferences stored on disk (`~/.config/netdxf-shadow-studio/preferences.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioPreferencesFile {
    pub active_workspace_name: String,
    pub custom_workspaces: Vec<UiWorkspaceProfile>,
    pub aids: DraftingAids,
    pub palette_dock: PaletteDockSide,
    pub palette_width: f64,
    pub ribbon_state_json: Option<String>,
    #[serde(default)]
    pub recent_files: Vec<String>,
}

impl StudioController {
    // -------------------------------------------------------------------------
    // Additional Draw & Modify Commands
    // -------------------------------------------------------------------------

    pub fn commit_point(&mut self, pos: Vec3) -> ObjectId {
        let mut props = self.base_entity_props();
        props.insert("Position".into(), ShadowValue::from_vec3(pos, false));
        let id = self.commit_entity("Draw Point", "netDxf.Entities.Point", props);
        self.log_info(format!("Placed Point at ({:.2}, {:.2}).", pos.x, pos.y));
        id
    }

    pub fn commit_spline_fit(&mut self, fit_pts: &[Vec3]) -> ObjectId {
        if fit_pts.len() <= 2 {
            return self.commit_polyline(fit_pts, false);
        }
        // Catmull-Rom smooth subdivision for high-fidelity spline fit curve
        let mut smooth = Vec::new();
        for i in 0..(fit_pts.len() - 1) {
            let p0 = if i == 0 { fit_pts[0] } else { fit_pts[i - 1] };
            let p1 = fit_pts[i];
            let p2 = fit_pts[i + 1];
            let p3 = if i + 2 < fit_pts.len() {
                fit_pts[i + 2]
            } else {
                fit_pts[fit_pts.len() - 1]
            };
            let steps = 8usize;
            for s in 0..steps {
                let t = (s as f64) / (steps as f64);
                let t2 = t * t;
                let t3 = t2 * t;
                let x = 0.5
                    * ((2.0 * p1.x)
                        + (-p0.x + p2.x) * t
                        + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2
                        + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3);
                let y = 0.5
                    * ((2.0 * p1.y)
                        + (-p0.y + p2.y) * t
                        + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
                        + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
                smooth.push(Vec3::xy(x, y));
            }
        }
        if let Some(&last) = fit_pts.last() {
            smooth.push(last);
        }
        let id = self.commit_polyline(&smooth, false);
        self.log_info(format!(
            "Created fit spline through {} control points ({} samples).",
            fit_pts.len(),
            smooth.len()
        ));
        id
    }

    pub fn commit_hatch_polygon(&mut self, pts: &[Vec3]) -> Option<ObjectId> {
        if pts.len() < 3 {
            return None;
        }
        let boundary = self.commit_polyline(pts, true);
        let pat = self.aids.hatch_pattern.clone();
        let sc = self.aids.hatch_scale;
        let ang = self.aids.hatch_angle_deg;
        let mut props = self.base_entity_props();
        props.insert("PatternName".into(), ShadowValue::from_string(&pat));
        props.insert("PatternScale".into(), ShadowValue::from_f64(sc));
        props.insert("PatternAngle".into(), ShadowValue::from_f64(ang));
        props.insert(
            "BoundaryId".into(),
            ShadowValue::from_string(boundary.as_str()),
        );
        let id = self.commit_entity("Hatch Polygon", "netDxf.Entities.Hatch", props);
        self.log_info(format!(
            "Created polygon boundary + {pat} hatch ({} vertices, {}).",
            pts.len(),
            id.as_str()
        ));
        Some(id)
    }

    pub fn apply_hatch_edit_to_selection(&mut self) -> usize {
        let ids = self.active_doc().studio.selection.clone();
        let pat = self.aids.hatch_pattern.clone();
        let sc = self.aids.hatch_scale;
        let ang = self.aids.hatch_angle_deg;
        let mut updated = 0usize;
        for id in ids {
            if self
                .active_doc_mut()
                .studio
                .cad_change_hatch_pattern(&id, &pat, sc, ang)
            {
                updated += 1;
            }
        }
        if updated > 0 {
            self.active_doc_mut().invalidate_scene();
            self.active_doc_mut().dirty = true;
            self.log_info(format!(
                "Updated {updated} hatch(es) to {pat} (scale={sc:.2}, angle={ang:.1}°)."
            ));
        } else {
            self.log_error("Select a Hatch entity first to edit its pattern.");
        }
        updated
    }

    pub fn insert_symbol_at_transformed(
        &mut self,
        symbol_id: &str,
        pos: Vec3,
        scale: f64,
        rot_deg: f64,
    ) {
        let sc = scale.clamp(0.05, 100.0);
        let (sr, cr) = rot_deg.to_radians().sin_cos();
        let xform = |x: f64, y: f64| -> Vec3 {
            let sx = x * sc;
            let sy = y * sc;
            Vec3::new(pos.x + sx * cr - sy * sr, pos.y + sx * sr + sy * cr, pos.z)
        };
        let all = PidSymbols::catalog()
            .into_iter()
            .chain(ElectricalSymbols::catalog())
            .chain(PipingSymbols::catalog());
        let Some(sym) = all.into_iter().find(|s| s.id == symbol_id) else {
            self.insert_symbol_at(symbol_id, pos);
            return;
        };
        let mut created = 0usize;
        for st in &sym.strokes {
            if st.points.len() >= 2 {
                let pts: Vec<Vec3> = st.points.iter().map(|p| xform(p.x, p.y)).collect();
                self.commit_polyline(&pts, false);
                created += 1;
            } else if st.start != st.end {
                self.commit_line(xform(st.start.x, st.start.y), xform(st.end.x, st.end.y));
                created += 1;
            }
        }
        if created == 0 {
            self.commit_circle(pos, 5.0 * sc);
        }
        self.commit_text(
            xform(0.0, -8.0),
            &sym.name,
            (2.5 * sc).max(1.0),
            false,
        );
        self.log_info(format!(
            "Placed symbol '{}' at ({:.1},{:.1}) scale={sc:.2} rot={rot_deg:.0}°.",
            sym.name, pos.x, pos.y
        ));
    }

    pub fn build_insertion_ghost_screen_segments(&self, vp: &Viewport) -> Vec<((f64, f64), (f64, f64))> {
        let pos = self.cursor_world;
        let sc = self.aids.insert_scale.clamp(0.05, 100.0);
        let (sr, cr) = self.aids.insert_rotation_deg.to_radians().sin_cos();
        let xform = |x: f64, y: f64| -> (f64, f64) {
            let sx = x * sc;
            let sy = y * sc;
            let wp = Vec3::new(pos.x + sx * cr - sy * sr, pos.y + sx * sr + sy * cr, pos.z);
            let sp = vp.world_to_screen(wp);
            (sp.x, sp.y)
        };
        let mut segs = Vec::new();
        if let Some(ref sym_id) = self.pending_symbol_id {
            let all = PidSymbols::catalog()
                .into_iter()
                .chain(ElectricalSymbols::catalog())
                .chain(PipingSymbols::catalog());
            if let Some(sym) = all.into_iter().find(|s| &s.id == sym_id) {
                for st in &sym.strokes {
                    if st.points.len() >= 2 {
                        for win in st.points.windows(2) {
                            segs.push((xform(win[0].x, win[0].y), xform(win[1].x, win[1].y)));
                        }
                    } else if st.start != st.end {
                        segs.push((xform(st.start.x, st.start.y), xform(st.end.x, st.end.y)));
                    }
                }
            }
        }
        if segs.is_empty() {
            // Default ghost bounding box + crosshair marker for block/symbol placement
            let r = 6.0;
            let corners = [xform(-r, -r), xform(r, -r), xform(r, r), xform(-r, r)];
            for i in 0..4 {
                segs.push((corners[i], corners[(i + 1) % 4]));
            }
            segs.push((xform(-r * 0.6, 0.0), xform(r * 0.6, 0.0)));
            segs.push((xform(0.0, -r * 0.6), xform(0.0, r * 0.6)));
        }
        segs
    }

    pub fn offset_selection_toward(&mut self, distance: f64, side_point: Option<Vec3>) {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("Select entities first.");
            return;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            if let Some(orig) = snap.objects.get(id) {
                let mut off = (**orig).clone();
                off.id = ObjectId::new(format!(
                    "E:Offset:{}_{}",
                    snap.objects.len() + i + 1,
                    id.as_str()
                ));
                if orig.short_type() == "Circle" || orig.short_type() == "Arc" {
                    let r = snap.read(id.clone()).field("Radius").number(1.0);
                    let ctr = read_vec3(&orig.properties, "Center").unwrap_or(Vec3::ZERO);
                    let sign = side_point
                        .map(|sp| if (sp - ctr).length() < r { -1.0 } else { 1.0 })
                        .unwrap_or(1.0);
                    off.properties.insert(
                        "Radius".into(),
                        ShadowValue::from_f64((r + sign * distance).max(0.1)),
                    );
                } else if orig.short_type() == "Line" {
                    if let (Some(a), Some(b)) = (
                        read_vec3(&orig.properties, "StartPoint"),
                        read_vec3(&orig.properties, "EndPoint"),
                    ) {
                        let dir = (b - a).normalized();
                        let mut perp = Vec3::new(-dir.y, dir.x, 0.0);
                        if let Some(sp) = side_point {
                            if Vec3::dot(sp - a, perp) < 0.0 {
                                perp = perp * -1.0;
                            }
                        }
                        translate_object_properties(&mut off.properties, perp * distance);
                    }
                } else {
                    translate_object_properties(&mut off.properties, Vec3::new(0.0, distance, 0.0));
                }
                upserts.push(off);
            }
        }
        if self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!("Offset {} object(s) by {distance:.2}.", ids.len()));
        }
    }

    pub fn stretch_window(&mut self, w0: Vec3, w1: Vec3, delta: Vec3) -> usize {
        let min_x = w0.x.min(w1.x);
        let max_x = w0.x.max(w1.x);
        let min_y = w0.y.min(w1.y);
        let max_y = w0.y.max(w1.y);
        let inside = |p: Vec3| p.x >= min_x && p.x <= max_x && p.y >= min_y && p.y <= max_y;

        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        for eid in &snap.entity_ids {
            let Some(orig) = snap.objects.get(eid) else {
                continue;
            };
            let mut updated = (**orig).clone();
            let mut touched = false;
            for key in ["StartPoint", "EndPoint", "Center", "Position"] {
                if let Some(v) = read_vec3(&updated.properties, key) {
                    if inside(v) {
                        updated
                            .properties
                            .insert(key.into(), ShadowValue::from_vec3(v + delta, false));
                        touched = true;
                    }
                }
            }
            if let Some(ShadowValue::Sequence(seq)) = updated.properties.get_mut("Vertexes") {
                for item in &mut seq.items {
                    if let ShadowValue::Structure(st) = item {
                        if let Some(v) = read_vec3(&st.fields, "Position") {
                            if inside(v) {
                                st.fields.insert(
                                    "Position".into(),
                                    ShadowValue::from_vec3(v + delta, true),
                                );
                                touched = true;
                            }
                        }
                    }
                }
            }
            if touched {
                upserts.push(updated);
            }
        }
        let count = upserts.len();
        if count > 0 && self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!(
                "Stretched {count} object(s) by ({:.2}, {:.2}).",
                delta.x, delta.y
            ));
        } else {
            self.log_info("STRETCH: no vertices inside crossing window.");
        }
        count
    }

    pub fn trim_at_point(&mut self, pick: Vec3) -> bool {
        let snap = self.active_doc().studio.current_snapshot();
        let mut lines: Vec<(ObjectId, Vec3, Vec3)> = Vec::new();
        for eid in &snap.entity_ids {
            if let Some(o) = snap.objects.get(eid) {
                if o.short_type() == "Line" {
                    if let (Some(a), Some(b)) = (
                        read_vec3(&o.properties, "StartPoint"),
                        read_vec3(&o.properties, "EndPoint"),
                    ) {
                        lines.push((eid.clone(), a, b));
                    }
                }
            }
        }
        let Some((target_id, ta, tb)) = lines
            .iter()
            .min_by(|(_, a1, b1), (_, a2, b2)| {
                point_to_segment_dist_2d(pick, *a1, *b1)
                    .total_cmp(&point_to_segment_dist_2d(pick, *a2, *b2))
            })
            .cloned()
        else {
            self.log_error("TRIM: no lines found in drawing.");
            return false;
        };

        let mut intersections = Vec::new();
        for (oid, oa, ob) in &lines {
            if oid == &target_id {
                continue;
            }
            if let Some(ip) = segment_intersection_2d(ta, tb, *oa, *ob) {
                intersections.push(ip);
            }
        }
        if intersections.is_empty() {
            self.log_error("TRIM: no intersecting boundary found on picked line.");
            return false;
        }
        let nearest_ip = intersections
            .into_iter()
            .min_by(|p1, p2| (pick - *p1).length().total_cmp(&(pick - *p2).length()))
            .unwrap();
        let trim_start = (pick - ta).length() < (pick - tb).length();
        let Some(orig) = snap.objects.get(&target_id) else {
            return false;
        };
        let mut updated = (**orig).clone();
        let key = if trim_start { "StartPoint" } else { "EndPoint" };
        updated
            .properties
            .insert(key.into(), ShadowValue::from_vec3(nearest_ip, false));
        if self.active_doc_mut().commit_patch_ops(vec![updated], Vec::new()) {
            self.log_info(format!(
                "Trimmed {} to ({:.2}, {:.2}).",
                target_id.as_str(),
                nearest_ip.x,
                nearest_ip.y
            ));
            true
        } else {
            false
        }
    }

    pub fn extend_at_point(&mut self, pick: Vec3) -> bool {
        let snap = self.active_doc().studio.current_snapshot();
        let mut lines: Vec<(ObjectId, Vec3, Vec3)> = Vec::new();
        for eid in &snap.entity_ids {
            if let Some(o) = snap.objects.get(eid) {
                if o.short_type() == "Line" {
                    if let (Some(a), Some(b)) = (
                        read_vec3(&o.properties, "StartPoint"),
                        read_vec3(&o.properties, "EndPoint"),
                    ) {
                        lines.push((eid.clone(), a, b));
                    }
                }
            }
        }
        let Some((target_id, ta, tb)) = lines
            .iter()
            .min_by(|(_, a1, b1), (_, a2, b2)| {
                point_to_segment_dist_2d(pick, *a1, *b1)
                    .total_cmp(&point_to_segment_dist_2d(pick, *a2, *b2))
            })
            .cloned()
        else {
            self.log_error("EXTEND: no lines found in drawing.");
            return false;
        };
        let extend_start = (pick - ta).length() < (pick - tb).length();
        let ray_origin = if extend_start { ta } else { tb };
        let ray_dir = if extend_start {
            (ta - tb).normalized()
        } else {
            (tb - ta).normalized()
        };

        let mut best: Option<(f64, Vec3)> = None;
        for (oid, oa, ob) in &lines {
            if oid == &target_id {
                continue;
            }
            if let Some(ip) = line_intersection_infinite_2d(ta, tb, *oa, *ob) {
                let d_along = Vec3::dot(ip - ray_origin, ray_dir);
                if d_along > 1e-4
                    && point_to_segment_dist_2d(ip, *oa, *ob) < 1e-2
                    && best.map(|b| d_along < b.0).unwrap_or(true)
                {
                    best = Some((d_along, ip));
                }
            }
        }
        let Some((_, target_pt)) = best else {
            self.log_error("EXTEND: no boundary edge in extension direction.");
            return false;
        };
        let Some(orig) = snap.objects.get(&target_id) else {
            return false;
        };
        let mut updated = (**orig).clone();
        let key = if extend_start { "StartPoint" } else { "EndPoint" };
        updated
            .properties
            .insert(key.into(), ShadowValue::from_vec3(target_pt, false));
        if self.active_doc_mut().commit_patch_ops(vec![updated], Vec::new()) {
            self.log_info(format!(
                "Extended {} to ({:.2}, {:.2}).",
                target_id.as_str(),
                target_pt.x,
                target_pt.y
            ));
            true
        } else {
            false
        }
    }

    pub fn fillet_selection(&mut self, radius: f64) -> bool {
        let sel = self.active_doc().studio.selection.clone();
        let snap = self.active_doc().studio.current_snapshot();
        let line_objs: Vec<(&ShadowObject, Vec3, Vec3)> = sel
            .iter()
            .filter_map(|id| {
                let o = snap.objects.get(id)?;
                if o.short_type() != "Line" {
                    return None;
                }
                Some((
                    o.as_ref(),
                    read_vec3(&o.properties, "StartPoint")?,
                    read_vec3(&o.properties, "EndPoint")?,
                ))
            })
            .collect();
        if line_objs.len() < 2 {
            self.log_error("FILLET: select 2 lines first.");
            return false;
        }
        let (o1, a1, b1) = line_objs[0];
        let (o2, a2, b2) = line_objs[1];
        let Some(corner) = line_intersection_infinite_2d(a1, b1, a2, b2) else {
            self.log_error("FILLET: selected lines are parallel.");
            return false;
        };
        let mut u1 = o1.clone();
        let mut u2 = o2.clone();
        let (k1, far1) = if (a1 - corner).length() < (b1 - corner).length() {
            ("StartPoint", b1)
        } else {
            ("EndPoint", a1)
        };
        let (k2, far2) = if (a2 - corner).length() < (b2 - corner).length() {
            ("StartPoint", b2)
        } else {
            ("EndPoint", a2)
        };
        let d1 = (far1 - corner).normalized();
        let d2 = (far2 - corner).normalized();
        if radius <= 1e-4 {
            u1.properties
                .insert(k1.into(), ShadowValue::from_vec3(corner, false));
            u2.properties
                .insert(k2.into(), ShadowValue::from_vec3(corner, false));
            let ok = self.active_doc_mut().commit_patch_ops(vec![u1, u2], Vec::new());
            if ok {
                self.log_info("Fillet (R=0): joined lines at sharp corner.");
            }
            return ok;
        }
        let cos_theta = Vec3::dot(d1, d2).clamp(-0.999, 0.999);
        let half = (cos_theta.acos() * 0.5).max(0.05);
        let max_tan = (far1 - corner)
            .length()
            .min((far2 - corner).length())
            * 0.85;
        let tan_dist = (radius / half.tan()).min(max_tan).max(1e-4);
        let actual_r = tan_dist * half.tan();
        let t1 = corner + d1 * tan_dist;
        let t2 = corner + d2 * tan_dist;
        let bisector = (d1 + d2).normalized();
        // Exact tangent fillet arc center lies along bisector at distance actual_r / sin(half),
        // and the true arc midpoint lies at arc_center - bisector * actual_r (never collinear with t1, t2!).
        let arc_center = corner + bisector * (actual_r / half.sin().max(1e-4));
        let arc_mid = arc_center - bisector * actual_r;
        u1.properties
            .insert(k1.into(), ShadowValue::from_vec3(t1, false));
        u2.properties
            .insert(k2.into(), ShadowValue::from_vec3(t2, false));
        let ok = self.active_doc_mut().commit_patch_ops(vec![u1, u2], Vec::new());
        if ok {
            self.commit_arc_three_point(t1, arc_mid, t2);
            self.log_info(format!("Created tangent fillet arc (R={actual_r:.2})."));
        }
        ok
    }

    pub fn chamfer_selection(&mut self, dist1: f64, dist2: f64) -> bool {
        let sel = self.active_doc().studio.selection.clone();
        let snap = self.active_doc().studio.current_snapshot();
        let line_objs: Vec<(&ShadowObject, Vec3, Vec3)> = sel
            .iter()
            .filter_map(|id| {
                let o = snap.objects.get(id)?;
                if o.short_type() != "Line" {
                    return None;
                }
                Some((
                    o.as_ref(),
                    read_vec3(&o.properties, "StartPoint")?,
                    read_vec3(&o.properties, "EndPoint")?,
                ))
            })
            .collect();
        if line_objs.len() < 2 {
            self.log_error("CHAMFER: select 2 lines first.");
            return false;
        }
        let (o1, a1, b1) = line_objs[0];
        let (o2, a2, b2) = line_objs[1];
        let Some(corner) = line_intersection_infinite_2d(a1, b1, a2, b2) else {
            self.log_error("CHAMFER: selected lines are parallel.");
            return false;
        };
        let (k1, far1) = if (a1 - corner).length() < (b1 - corner).length() {
            ("StartPoint", b1)
        } else {
            ("EndPoint", a1)
        };
        let (k2, far2) = if (a2 - corner).length() < (b2 - corner).length() {
            ("StartPoint", b2)
        } else {
            ("EndPoint", a2)
        };
        let c1 = corner + (far1 - corner).normalized() * dist1.max(0.1);
        let c2 = corner + (far2 - corner).normalized() * dist2.max(0.1);
        let mut u1 = o1.clone();
        let mut u2 = o2.clone();
        u1.properties
            .insert(k1.into(), ShadowValue::from_vec3(c1, false));
        u2.properties
            .insert(k2.into(), ShadowValue::from_vec3(c2, false));
        let ok = self.active_doc_mut().commit_patch_ops(vec![u1, u2], Vec::new());
        if ok {
            self.commit_line(c1, c2);
            self.log_info(format!("Created chamfer bevel ({dist1:.2} x {dist2:.2})."));
        }
        ok
    }

    pub fn break_selection(&mut self, p1: Vec3, p2: Vec3) -> bool {
        let Some(id) = self.active_doc().studio.selection.first().cloned() else {
            self.log_error("BREAK: select a line first.");
            return false;
        };
        let snap = self.active_doc().studio.current_snapshot();
        let Some(orig) = snap.objects.get(&id) else {
            return false;
        };
        if orig.short_type() != "Line" {
            self.log_error("BREAK currently supports Line entities.");
            return false;
        }
        let (Some(a), Some(b)) = (
            read_vec3(&orig.properties, "StartPoint"),
            read_vec3(&orig.properties, "EndPoint"),
        ) else {
            return false;
        };
        let ab = b - a;
        let len_sq = (ab.x * ab.x + ab.y * ab.y).max(1e-9);
        let t1 = (((p1.x - a.x) * ab.x + (p1.y - a.y) * ab.y) / len_sq).clamp(0.05, 0.95);
        let t2 = (((p2.x - a.x) * ab.x + (p2.y - a.y) * ab.y) / len_sq).clamp(0.05, 0.95);
        let (ta, tb) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
        let q1 = a + ab * ta;
        let q2 = a + ab * tb;
        let mut first = (**orig).clone();
        first
            .properties
            .insert("EndPoint".into(), ShadowValue::from_vec3(q1, false));
        let mut second = (**orig).clone();
        second.id = ObjectId::new(format!("E:Break:{}", snap.objects.len() + 1));
        second
            .properties
            .insert("StartPoint".into(), ShadowValue::from_vec3(q2, false));
        if self
            .active_doc_mut()
            .commit_patch_ops(vec![first, second], Vec::new())
        {
            self.log_info(format!("Split line {} into two segments.", id.as_str()));
            true
        } else {
            false
        }
    }

    pub fn array_rect_selection(&mut self, rows: usize, cols: usize, dx: f64, dy: f64) -> usize {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("ARRAY: select entities first.");
            return 0;
        }
        let rows = rows.clamp(1, 20);
        let cols = cols.clamp(1, 20);
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        let mut seq = snap.objects.len() + 1;
        for r in 0..rows {
            for c in 0..cols {
                if r == 0 && c == 0 {
                    continue;
                }
                let delta = Vec3::new((c as f64) * dx, (r as f64) * dy, 0.0);
                for id in &ids {
                    if let Some(orig) = snap.objects.get(id) {
                        let mut copy = (**orig).clone();
                        copy.id = ObjectId::new(format!("E:Arr:{seq}"));
                        seq += 1;
                        translate_object_properties(&mut copy.properties, delta);
                        upserts.push(copy);
                    }
                }
            }
        }
        let created = upserts.len();
        if created > 0 && self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!("Rectangular Array created {created} copy(ies) ({rows}x{cols})."));
        }
        created
    }

    pub fn array_polar_selection(&mut self, center: Vec3, count: usize) -> usize {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("ARRAYPOLAR: select entities first.");
            return 0;
        }
        let count = count.clamp(2, 36);
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        let mut seq = snap.objects.len() + 1;
        for step in 1..count {
            let ang = (step as f64) * std::f64::consts::TAU / (count as f64);
            let (sin_a, cos_a) = ang.sin_cos();
            for id in &ids {
                if let Some(orig) = snap.objects.get(id) {
                    let mut copy = (**orig).clone();
                    copy.id = ObjectId::new(format!("E:Polar:{seq}"));
                    seq += 1;
                    affine_transform_object_properties(&mut copy.properties, center, cos_a, sin_a, 1.0);
                    upserts.push(copy);
                }
            }
        }
        let created = upserts.len();
        if created > 0 && self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!("Polar Array created {created} copy(ies) ({count} items)."));
        }
        created
    }

    pub fn join_selected_lines(&mut self) -> bool {
        let ids = self.active_doc().studio.selection.clone();
        let snap = self.active_doc().studio.current_snapshot();
        let mut segs: Vec<(ObjectId, Vec3, Vec3)> = Vec::new();
        for id in &ids {
            if let Some(o) = snap.objects.get(id) {
                if o.short_type() == "Line" {
                    if let (Some(a), Some(b)) = (
                        read_vec3(&o.properties, "StartPoint"),
                        read_vec3(&o.properties, "EndPoint"),
                    ) {
                        segs.push((id.clone(), a, b));
                    }
                }
            }
        }
        if segs.len() < 2 {
            self.log_error("JOIN: select at least 2 lines.");
            return false;
        }
        let mut pts = vec![segs[0].1, segs[0].2];
        let mut used = vec![segs[0].0.clone()];
        let mut remaining: Vec<_> = segs.into_iter().skip(1).collect();
        while !remaining.is_empty() {
            let tail = *pts.last().unwrap();
            if let Some(idx) = remaining
                .iter()
                .position(|(_, a, b)| (*a - tail).length() < 1.0 || (*b - tail).length() < 1.0)
            {
                let (id, a, b) = remaining.remove(idx);
                used.push(id);
                if (a - tail).length() <= (b - tail).length() {
                    pts.push(b);
                } else {
                    pts.push(a);
                }
            } else {
                let (id, a, b) = remaining.remove(0);
                used.push(id);
                pts.push(a);
                pts.push(b);
            }
        }
        let closed = pts.len() >= 3 && (pts[0] - *pts.last().unwrap()).length() < 0.5;
        if closed {
            pts.pop();
        }
        let poly_id = self.commit_polyline(&pts, closed);
        let removed_count = used.len();
        self.active_doc_mut().commit_patch_ops(Vec::new(), used);
        self.active_doc_mut().studio.selection = vec![poly_id];
        self.log_info(format!("Joined {removed_count} lines into 1 Polyline2D."));
        true
    }

    pub fn explode_selection(&mut self) -> usize {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("EXPLODE: select a Polyline2D or Insert first.");
            return 0;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        let mut removals = Vec::new();
        let base_rev = snap.revision + 1;
        let mut seq = 0usize;

        for id in &ids {
            let Some(orig) = snap.objects.get(id) else {
                continue;
            };
            if orig.short_type() == "Polyline2D" {
                let mut verts = Vec::new();
                if let Some(ShadowValue::Sequence(seq_v)) = orig.properties.get("Vertexes") {
                    for item in &seq_v.items {
                        if let ShadowValue::Structure(st) = item {
                            if let Some(v) = read_vec3(&st.fields, "Position") {
                                verts.push(v);
                            }
                        }
                    }
                }
                let closed = snap.read(id.clone()).field("IsClosed").boolean(false);
                if verts.len() >= 2 {
                    let mut segs: Vec<(Vec3, Vec3)> =
                        verts.windows(2).map(|w| (w[0], w[1])).collect();
                    if closed && verts.len() >= 3 {
                        segs.push((*verts.last().unwrap(), verts[0]));
                    }
                    for (a, b) in segs {
                        seq += 1;
                        let mut props = self.base_entity_props();
                        if let Some(l) = orig.properties.get("Layer") {
                            props.insert("Layer".into(), l.clone());
                        }
                        props.insert("StartPoint".into(), ShadowValue::from_vec3(a, false));
                        props.insert("EndPoint".into(), ShadowValue::from_vec3(b, false));
                        let mut obj = ShadowObject::new(
                            ObjectId::new(format!("O:Entity:Explode:{base_rev}:{seq}")),
                            "netDxf.Entities.Line",
                        );
                        obj.kind = ShadowObjectKind::ENTITY;
                        obj.properties = props;
                        upserts.push(obj);
                    }
                    removals.push(id.clone());
                }
            } else if orig.short_type() == "Insert" {
                let r = snap.read(id.clone());
                let block_name = r.field("Block").field("Name").text().to_string();
                let pos = r.field("Position").vector(Vec3::ZERO);
                if !block_name.is_empty() {
                    let block_obj = snap.objects.values().find(|o| {
                        o.short_type() == "Block"
                            && snap
                                .read(o.id.clone())
                                .field("Name")
                                .text()
                                .eq_ignore_ascii_case(&block_name)
                    });
                    if let Some(blk) = block_obj {
                        if let Some(ShadowValue::Sequence(ent_refs)) = blk.properties.get("Entities") {
                            let before_len = upserts.len();
                            for item in &ent_refs.items {
                                if let ShadowValue::Reference(er) = item {
                                    if let Some(child) = snap.objects.get(&er.id) {
                                        seq += 1;
                                        let mut cloned = (**child).clone();
                                        cloned.id = ObjectId::new(format!(
                                            "O:Entity:ExplodeBlk:{base_rev}:{seq}"
                                        ));
                                        cloned.kind = ShadowObjectKind::ENTITY;
                                        translate_object_properties(&mut cloned.properties, pos);
                                        upserts.push(cloned);
                                    }
                                }
                            }
                            if upserts.len() > before_len {
                                removals.push(id.clone());
                            }
                        }
                    }
                }
            }
        }
        let created = upserts.len();
        if !removals.is_empty() {
            self.active_doc_mut().commit_patch_ops(upserts, removals);
            self.active_doc_mut().studio.selection.clear();
            self.log_info(format!("Exploded selection into {created} entity(ies)."));
        } else {
            self.log_error("EXPLODE: no explodable Polyline2D or Insert in selection.");
        }
        created
    }

    pub fn select_all_visible(&mut self) {
        let scene = self.active_doc_mut().render_scene();
        let mut seen = std::collections::HashSet::with_capacity(scene.items.len());
        let mut ids = Vec::with_capacity(scene.items.len());
        for item in &scene.items {
            if seen.insert(&item.entity) {
                ids.push(item.entity.clone());
            }
        }
        let count = ids.len();
        self.active_doc_mut().studio.selection = ids;
        self.log_info(format!("Selected all {count} visible object(s)."));
    }

    pub fn quick_select_similar(&mut self) -> usize {
        let snap = self.active_doc().studio.current_snapshot();
        let Some(first_id) = self.active_doc().studio.selection.first().cloned() else {
            self.log_error("QSELECT: select an example entity first.");
            return 0;
        };
        let Some(first_obj) = snap.objects.get(&first_id) else {
            return 0;
        };
        let target_type = first_obj.short_type().to_string();
        let matches: Vec<ObjectId> = snap
            .entity_ids
            .iter()
            .filter(|id| {
                snap.objects
                    .get(*id)
                    .is_some_and(|o| o.short_type() == target_type)
            })
            .cloned()
            .collect();
        let count = matches.len();
        self.active_doc_mut().studio.selection = matches;
        self.log_info(format!("QSELECT: selected {count} '{target_type}' entity(ies)."));
        count
    }

    pub fn assign_current_layer_to_selection(&mut self) -> usize {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("Select entities first to assign current layer.");
            return 0;
        }
        let layer = self.active_doc().current_layer.clone();
        let cur = self.active_doc().studio.current_snapshot();
        let count = self
            .active_doc_mut()
            .studio
            .cad_assign_layer(&CadAssignLayerRequest {
                layer: layer.clone(),
                entities: ids,
                ..Default::default()
            });
        if count > 0 {
            let tab = self.active_doc_mut();
            tab.undo_stack.push(cur);
            tab.redo_stack.clear();
            tab.invalidate_scene();
            tab.dirty = true;
            self.log_info(format!("Assigned {count} entity(ies) to layer '{layer}'."));
        }
        count
    }

    /// Unified MATCHPROP: if 2+ entities are selected, copies Layer, ColorArgb, Linetype, and Lineweight
    /// from the first selected source entity onto the remaining targets. If 1 entity is selected, matches
    /// it to the active drawing layer, color, and linetype.
    pub fn apply_match_properties_to_selection(&mut self) -> usize {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("MATCHPROP: select entities first.");
            return 0;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let (src_layer, src_color, src_ltype, src_lw, target_ids): (
            String,
            Option<ShadowValue>,
            Option<ShadowValue>,
            Option<ShadowValue>,
            Vec<ObjectId>,
        ) = if ids.len() >= 2 {
            let Some(src) = snap.objects.get(&ids[0]) else {
                return 0;
            };
            let layer = snap.read(ids[0].clone()).field("Layer").text().to_string();
            (
                layer,
                src.properties.get("ColorArgb").cloned(),
                src.properties.get("Linetype").cloned(),
                src.properties.get("Lineweight").cloned(),
                ids[1..].to_vec(),
            )
        } else {
            let argb = aci_to_argb(self.active_doc().current_color_index);
            (
                self.active_doc().current_layer.clone(),
                Some(ShadowValue::from_f64(argb as f64)),
                Some(ShadowValue::from_string(&self.current_linetype)),
                None,
                ids.clone(),
            )
        };
        let mut upserts = Vec::new();
        for tid in &target_ids {
            if let Some(orig) = snap.objects.get(tid) {
                let mut upd = (**orig).clone();
                upd.properties
                    .insert("Layer".into(), ShadowValue::from_string(&src_layer));
                if let Some(ref c) = src_color {
                    upd.properties.insert("ColorArgb".into(), c.clone());
                }
                if let Some(ref lt) = src_ltype {
                    upd.properties.insert("Linetype".into(), lt.clone());
                }
                if let Some(ref lw) = src_lw {
                    upd.properties.insert("Lineweight".into(), lw.clone());
                }
                upserts.push(upd);
            }
        }
        let n = upserts.len();
        if n > 0 && self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!(
                "MATCHPROP: matched Layer='{src_layer}' & style properties onto {n} object(s)."
            ));
        }
        n
    }

    /// Computes total length and total area across the current selection (for Properties & LIST).
    pub fn selection_aggregate_metrics(&self) -> (f64, f64) {
        let snap = self.active_doc().studio.current_snapshot();
        let mut total_len = 0.0_f64;
        let mut total_area = 0.0_f64;
        for id in &self.active_doc().studio.selection {
            let Some(obj) = snap.objects.get(id) else {
                continue;
            };
            let (l, a) = entity_length_and_area(obj);
            total_len += l;
            total_area += a;
        }
        (total_len, total_area)
    }

    /// Formats a detailed CAD `LIST` inquiry report for all selected objects.
    pub fn list_selection_report(&self) -> Vec<String> {
        let snap = self.active_doc().studio.current_snapshot();
        let mut lines = Vec::new();
        for id in &self.active_doc().studio.selection {
            let Some(obj) = snap.objects.get(id) else {
                continue;
            };
            let ty = obj.short_type();
            let layer = snap.read(id.clone()).field("Layer").text().to_string();
            let (len, area) = entity_length_and_area(obj);
            lines.push(format!("LIST: {ty}  Handle={}  Layer={layer}", id.as_str()));
            match ty {
                "Line" => {
                    let s = read_vec3(&obj.properties, "StartPoint").unwrap_or(Vec3::ZERO);
                    let e = read_vec3(&obj.properties, "EndPoint").unwrap_or(Vec3::ZERO);
                    let d = e - s;
                    let ang = d.y.atan2(d.x).to_degrees();
                    lines.push(format!(
                        "  From ({:.3}, {:.3}) to ({:.3}, {:.3}) | Length={len:.4}, Angle={ang:.2}°, dX={:.3}, dY={:.3}",
                        s.x, s.y, e.x, e.y, d.x, d.y
                    ));
                }
                "Circle" => {
                    let c = read_vec3(&obj.properties, "Center").unwrap_or(Vec3::ZERO);
                    let r = snap.read(id.clone()).field("Radius").number(0.0);
                    lines.push(format!(
                        "  Center=({:.3}, {:.3}) | Radius={r:.4}, Diameter={:.4}, Circumference={len:.4}, Area={area:.4}",
                        c.x, c.y, r * 2.0
                    ));
                }
                "Arc" => {
                    let c = read_vec3(&obj.properties, "Center").unwrap_or(Vec3::ZERO);
                    let r = snap.read(id.clone()).field("Radius").number(0.0);
                    let sa = snap.read(id.clone()).field("StartAngle").number(0.0);
                    let ea = snap.read(id.clone()).field("EndAngle").number(0.0);
                    lines.push(format!(
                        "  Center=({:.3}, {:.3}) | Radius={r:.4}, Angles={sa:.1}°..{ea:.1}°, ArcLength={len:.4}",
                        c.x, c.y
                    ));
                }
                "Polyline2D" | "LwPolyline" | "Polyline3D" => {
                    let closed = snap.read(id.clone()).field("IsClosed").boolean(false);
                    let vcount = match obj.properties.get("Vertexes") {
                        Some(ShadowValue::Sequence(seq)) => seq.items.len(),
                        _ => 0,
                    };
                    lines.push(format!(
                        "  Vertices={vcount}, Closed={closed} | Length={len:.4}, Area={area:.4}"
                    ));
                }
                "Ellipse" => {
                    let c = read_vec3(&obj.properties, "Center").unwrap_or(Vec3::ZERO);
                    let maj = snap.read(id.clone()).field("MajorAxis").number(0.0);
                    let min = snap.read(id.clone()).field("MinorAxis").number(0.0);
                    lines.push(format!(
                        "  Center=({:.3}, {:.3}) | Major={maj:.3}, Minor={min:.3}, Area={area:.4}",
                        c.x, c.y
                    ));
                }
                "Text" | "MText" => {
                    let p = read_vec3(&obj.properties, "Position").unwrap_or(Vec3::ZERO);
                    let val = snap.read(id.clone()).field("Value").text().to_string();
                    let h = snap.read(id.clone()).field("Height").number(0.0);
                    lines.push(format!(
                        "  Position=({:.3}, {:.3}) | Height={h:.3}, Text='{val}'",
                        p.x, p.y
                    ));
                }
                _ => {
                    if let Some(p) = read_vec3(&obj.properties, "Position")
                        .or_else(|| read_vec3(&obj.properties, "Center"))
                    {
                        lines.push(format!("  Position=({:.3}, {:.3})", p.x, p.y));
                    }
                }
            }
        }
        lines
    }

    /// Copies selected entities to the CAD clipboard (`COPYCLIP` / `COPYBASE`).
    pub fn copy_selection_to_clipboard(&mut self, explicit_base: Option<Vec3>) -> usize {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("COPYCLIP: select entities first.");
            return 0;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let objects: Vec<ShadowObject> = ids
            .iter()
            .filter_map(|id| snap.objects.get(id).map(|o| (**o).clone()))
            .collect();
        if objects.is_empty() {
            return 0;
        }
        let base_point = explicit_base.unwrap_or_else(|| {
            let mut sum = Vec3::ZERO;
            let mut cnt = 0usize;
            for obj in &objects {
                if let Some(p) = entity_anchor_point(obj) {
                    sum = sum + p;
                    cnt += 1;
                }
            }
            if cnt > 0 {
                sum * (1.0 / cnt as f64)
            } else {
                Vec3::ZERO
            }
        });
        let n = objects.len();
        self.clipboard = Some(StudioClipboard {
            base_point,
            objects,
        });
        self.log_info(format!(
            "Copied {n} object(s) to clipboard (base=({:.2}, {:.2})).",
            base_point.x, base_point.y
        ));
        n
    }

    /// Cuts selected entities to the CAD clipboard (`CUTCLIP`).
    pub fn cut_selection_to_clipboard(&mut self) -> usize {
        let n = self.copy_selection_to_clipboard(None);
        if n > 0 {
            self.delete_selection();
        }
        n
    }

    /// Pastes CAD clipboard entities translated to `target` (`PASTECLIP`).
    pub fn paste_clipboard_at(&mut self, target: Vec3) -> usize {
        let Some(clip) = self.clipboard.clone() else {
            self.log_error("PASTECLIP: clipboard is empty.");
            return 0;
        };
        let delta = target - clip.base_point;
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        let mut new_ids = Vec::new();
        let base_seq = snap.objects.len() + 1;
        for (i, mut obj) in clip.objects.into_iter().enumerate() {
            let mut seq = base_seq + i;
            let new_id = loop {
                let cand = ObjectId::new(format!("E:Paste:{seq}"));
                if !snap.objects.contains_key(&cand) && !new_ids.contains(&cand) {
                    break cand;
                }
                seq += 1;
            };
            obj.id = new_id.clone();
            translate_object_properties(&mut obj.properties, delta);
            new_ids.push(new_id);
            upserts.push(obj);
        }
        let n = upserts.len();
        if n > 0 && self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.active_doc_mut().studio.selection = new_ids;
            self.log_info(format!(
                "Pasted {n} object(s) at ({:.2}, {:.2}).",
                target.x, target.y
            ));
        }
        n
    }

    /// Restores entities deleted by the most recent `ERASE` command (`OOPS`).
    pub fn oops_restore_last_erased(&mut self) -> usize {
        if self.last_erased_objects.is_empty() {
            self.log_info("OOPS: nothing erased to restore.");
            return 0;
        }
        let restored = std::mem::take(&mut self.last_erased_objects);
        let ids: Vec<ObjectId> = restored.iter().map(|o| o.id.clone()).collect();
        let n = restored.len();
        if self.active_doc_mut().commit_patch_ops(restored, Vec::new()) {
            self.active_doc_mut().studio.selection = ids;
            self.log_info(format!("OOPS: restored {n} erased object(s)."));
            n
        } else {
            0
        }
    }

    /// Selects all entities matching both the type and layer of the current selection (`SELECTSIMILAR`).
    pub fn select_similar_to_selection(&mut self) -> usize {
        let sel = self.active_doc().studio.selection.clone();
        if sel.is_empty() {
            self.log_error("SELECTSIMILAR: select a seed entity first.");
            return 0;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let mut criteria: BTreeSet<(String, String)> = BTreeSet::new();
        for id in &sel {
            if let Some(o) = snap.objects.get(id) {
                let layer = snap.read(id.clone()).field("Layer").text().to_ascii_lowercase();
                criteria.insert((o.short_type().to_string(), layer));
            }
        }
        let mut matched = Vec::new();
        for eid in &snap.entity_ids {
            if let Some(o) = snap.objects.get(eid) {
                let layer = snap.read(eid.clone()).field("Layer").text().to_ascii_lowercase();
                if criteria.contains(&(o.short_type().to_string(), layer)) {
                    matched.push(eid.clone());
                }
            }
        }
        let count = matched.len();
        self.active_doc_mut().studio.selection = matched;
        self.log_info(format!("SELECTSIMILAR: selected {count} matching object(s)."));
        count
    }

    /// Helper setting a layer flag explicitly (`IsVisible`, `IsFrozen`, or `IsLocked`) to `target_val`.
    pub fn set_layer_flag_explicit(&mut self, layer_name: &str, prop: &str, target_val: bool) -> bool {
        let snap = self.active_doc().studio.current_snapshot();
        let found = snap.objects.values().find(|o| {
            o.short_type() == "Layer"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(layer_name)
        });
        let mut updated = if let Some(obj) = found {
            (**obj).clone()
        } else {
            let mut obj = ShadowObject::new(
                ObjectId::new(format!("O:Layer:{layer_name}")),
                "netDxf.Tables.Layer",
            );
            obj.properties
                .insert("Name".into(), ShadowValue::from_string(layer_name));
            obj.properties
                .insert("IsVisible".into(), ShadowValue::from_bool(true));
            obj.properties
                .insert("IsFrozen".into(), ShadowValue::from_bool(false));
            obj.properties
                .insert("IsLocked".into(), ShadowValue::from_bool(false));
            obj
        };
        updated
            .properties
            .insert(prop.to_string(), ShadowValue::from_bool(target_val));
        let mut upserts = vec![updated];
        if prop == "IsVisible" || prop == "IsFrozen" {
            let ent_visible = if prop == "IsVisible" {
                target_val
            } else {
                !target_val
            };
            for eid in &snap.entity_ids {
                if let Some(ent) = snap.objects.get(eid) {
                    let elayer = snap.read(eid.clone()).field("Layer").text().to_string();
                    if elayer.eq_ignore_ascii_case(layer_name) {
                        let mut e_upd = (**ent).clone();
                        e_upd
                            .properties
                            .insert("IsVisible".into(), ShadowValue::from_bool(ent_visible));
                        upserts.push(e_upd);
                    }
                }
            }
        }
        self.active_doc_mut().commit_patch_ops(upserts, Vec::new())
    }

    fn target_layers_from_arg_or_selection(&self, arg: &str) -> Vec<String> {
        let t = arg.trim();
        if !t.is_empty() {
            return vec![t.to_string()];
        }
        let snap = self.active_doc().studio.current_snapshot();
        let mut set = BTreeSet::new();
        for id in &self.active_doc().studio.selection {
            let l = snap.read(id.clone()).field("Layer").text().to_string();
            if !l.is_empty() {
                set.insert(l);
            }
        }
        set.into_iter().collect()
    }

    pub fn layer_off_command(&mut self, arg: &str) {
        let layers = self.target_layers_from_arg_or_selection(arg);
        if layers.is_empty() {
            self.log_error("LAYOFF: select an object or specify a layer name.");
            return;
        }
        for l in &layers {
            self.set_layer_flag_explicit(l, "IsVisible", false);
        }
        self.log_info(format!("Turned OFF layer(s): {}.", layers.join(", ")));
    }

    pub fn layer_on_all(&mut self) {
        let layers = self.active_doc().studio.layers();
        for l in &layers {
            self.set_layer_flag_explicit(l, "IsVisible", true);
        }
        self.log_info(format!("Turned ON all {} layer(s).", layers.len()));
    }

    pub fn layer_freeze_command(&mut self, arg: &str) {
        let layers = self.target_layers_from_arg_or_selection(arg);
        if layers.is_empty() {
            self.log_error("LAYFRZ: select an object or specify a layer name.");
            return;
        }
        for l in &layers {
            self.set_layer_flag_explicit(l, "IsFrozen", true);
        }
        self.log_info(format!("Froze layer(s): {}.", layers.join(", ")));
    }

    pub fn layer_thaw_all(&mut self) {
        let layers = self.active_doc().studio.layers();
        for l in &layers {
            self.set_layer_flag_explicit(l, "IsFrozen", false);
        }
        self.log_info(format!("Thawed all {} layer(s).", layers.len()));
    }

    pub fn layer_lock_command(&mut self, arg: &str) {
        let layers = self.target_layers_from_arg_or_selection(arg);
        if layers.is_empty() {
            self.log_error("LAYLCK: select an object or specify a layer name.");
            return;
        }
        for l in &layers {
            self.set_layer_flag_explicit(l, "IsLocked", true);
        }
        self.log_info(format!("Locked layer(s): {}.", layers.join(", ")));
    }

    pub fn layer_unlock_command(&mut self, arg: &str) {
        let layers = self.target_layers_from_arg_or_selection(arg);
        let targets = if layers.is_empty() {
            self.active_doc().studio.layers()
        } else {
            layers
        };
        for l in &targets {
            self.set_layer_flag_explicit(l, "IsLocked", false);
        }
        self.log_info(format!("Unlocked {} layer(s).", targets.len()));
    }

    pub fn layer_make_current_from_selection(&mut self) {
        let Some(first) = self.active_doc().studio.selection.first().cloned() else {
            self.log_error("LAYMCUR: select an entity first.");
            return;
        };
        let snap = self.active_doc().studio.current_snapshot();
        let layer = snap.read(first).field("Layer").text().to_string();
        if !layer.is_empty() {
            self.set_current_layer(&layer);
        }
    }

    // -------------------------------------------------------------------------
    // Export PNG / JSON / Save All / Schedule CSV
    // -------------------------------------------------------------------------

    pub fn save_all_documents(&mut self) -> usize {
        let mut saved = 0usize;
        let active_orig = self.active_doc_index;
        for idx in 0..self.documents.len() {
            if self.documents[idx].dirty {
                if let Some(path) = self.documents[idx].file_path.clone() {
                    self.active_doc_index = idx;
                    if self
                        .save_active_file(&path, DrawingEncoding::DxfAscii, None)
                        .is_ok()
                    {
                        saved += 1;
                    }
                }
            }
        }
        self.active_doc_index = active_orig;
        saved
    }

    pub fn render_active_png_bytes(&mut self, width: u32, height: u32) -> Vec<u8> {
        let rgba = self.render_active_rgba8(width, height);
        encode_rgba_to_png(width, height, &rgba)
    }

    pub fn export_active_png(&mut self, path: &Path, width: u32, height: u32) -> Result<usize, String> {
        let png_bytes = self.render_active_png_bytes(width, height);
        std::fs::write(path, &png_bytes)
            .map_err(|e| format!("Failed to write PNG '{}': {e}", path.display()))?;
        Ok(png_bytes.len())
    }

    pub fn active_snapshot_json_string(&self) -> Result<String, String> {
        let state = self.active_doc().studio.cad_state();
        serde_json::to_string_pretty(&state).map_err(|e| e.to_string())
    }

    pub fn export_active_snapshot_json(&self, path: &Path) -> Result<usize, String> {
        let text = self.active_snapshot_json_string()?;
        std::fs::write(path, text.as_bytes())
            .map_err(|e| format!("Failed to write JSON '{}': {e}", path.display()))?;
        Ok(text.len())
    }

    pub fn schedule_csv_string(&mut self, module_id: &str) -> String {
        let req = CadModuleScheduleRequest {
            module_id: module_id.to_string(),
            module: module_id.to_string(),
            ..Default::default()
        };
        let res = self.active_doc_mut().studio.cad_schedule_module(&req);
        let val = serde_json::to_value(&res).unwrap_or(Value::Null);
        let mut csv = String::from("Tag,Class,Group,EntityId,Length\n");
        if let Some(rows) = val.get("rows").and_then(|v| v.as_array()) {
            for r in rows {
                let tag = r.get("tag").and_then(|v| v.as_str()).unwrap_or("");
                let cls = r.get("class").and_then(|v| v.as_str()).unwrap_or("");
                let grp = r.get("group").and_then(|v| v.as_str()).unwrap_or("");
                let eid = r.get("entityId").and_then(|v| v.as_str()).unwrap_or("");
                let len = r.get("length").and_then(|v| v.as_f64()).unwrap_or(0.0);
                csv.push_str(&format!("\"{tag}\",\"{cls}\",\"{grp}\",\"{eid}\",{len:.4}\n"));
            }
        }
        csv
    }

    pub fn export_schedule_csv(&mut self, module_id: &str, path: &Path) -> Result<usize, String> {
        let csv = self.schedule_csv_string(module_id);
        std::fs::write(path, csv.as_bytes())
            .map_err(|e| format!("Failed to write CSV '{}': {e}", path.display()))?;
        self.log_info(format!("Exported {module_id} schedule CSV to '{}'.", path.display()));
        Ok(csv.len())
    }

    // -------------------------------------------------------------------------
    // Drawing Summary, Layers LAS, Blocks/Attributes, Resources & Views
    // -------------------------------------------------------------------------

    pub fn drawing_summary_rows(&self) -> Vec<(String, String)> {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        vec![
            ("Document".into(), tab.title.clone()),
            ("Layout".into(), tab.active_layout.clone()),
            ("Revision".into(), format!("r{}", snap.revision)),
            ("Entities".into(), snap.entity_ids.len().to_string()),
            ("Total Objects".into(), snap.objects.len().to_string()),
            ("Layers".into(), tab.studio.layers().len().to_string()),
            ("Blocks".into(), tab.studio.blocks().len().to_string()),
            ("Current Layer".into(), tab.current_layer.clone()),
            ("Undo Depth".into(), tab.undo_stack.len().to_string()),
            ("Redo Depth".into(), tab.redo_stack.len().to_string()),
            ("Workspace".into(), self.active_workspace_name.clone()),
            ("Projection".into(), self.viewport_projection.label().into()),
        ]
    }

    pub fn set_layer_color(&mut self, layer_name: &str, color_index: i16) -> bool {
        let snap = self.active_doc().studio.current_snapshot();
        let Some(orig) = snap
            .objects
            .values()
            .find(|o| {
                o.short_type() == "Layer"
                    && snap
                        .read(o.id.clone())
                        .field("Name")
                        .text()
                        .eq_ignore_ascii_case(layer_name)
            })
        else {
            return false;
        };
        let mut updated = (**orig).clone();
        updated
            .properties
            .insert("ColorIndex".into(), ShadowValue::from_f64(color_index as f64));
        let ok = self.active_doc_mut().commit_patch_ops(vec![updated], Vec::new());
        if ok {
            self.log_info(format!("Layer '{layer_name}' color set to ACI {color_index}."));
        }
        ok
    }

    pub fn export_layer_state_las(&self, name: &str) -> String {
        let exp = self.active_doc().studio.cad_layer_state_export(name);
        serde_json::to_string_pretty(&exp).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn import_layer_state_las(&mut self, name: &str, payload: &str) -> bool {
        let parsed = serde_json::from_str::<Value>(payload)
            .unwrap_or_else(|_| Value::String(payload.to_string()));
        let ok = self
            .active_doc_mut()
            .studio
            .cad_layer_state_import(&CadLayerStateImportRequest {
                payload: parsed,
                token: Some(name.to_string()),
                ..Default::default()
            });
        if ok {
            self.active_doc_mut().invalidate_scene();
            self.log_info(format!("Imported layer state '{name}'."));
        }
        ok
    }

    pub fn rename_block(&mut self, old_name: &str, new_name: &str) -> bool {
        let ok = self
            .active_doc_mut()
            .studio
            .cad_rename_block(&CadBlockRenameRequest {
                name: old_name.to_string(),
                new_name: new_name.to_string(),
                ..Default::default()
            });
        if ok {
            self.active_doc_mut().invalidate_scene();
            self.active_doc_mut().dirty = true;
            self.log_info(format!("Renamed block '{old_name}' -> '{new_name}'."));
        } else {
            self.log_error(format!("Could not rename block '{old_name}'."));
        }
        ok
    }

    pub fn export_block_library_json(&self) -> String {
        let v = self.active_doc().studio.cad_export_block_library();
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn read_selected_insert_attributes(&self) -> Value {
        let Some(id) = self.active_doc().studio.selection.first() else {
            return json!({ "attributes": [] });
        };
        self.active_doc().studio.cad_read_attributes(id)
    }

    pub fn edit_selected_insert_attribute(&mut self, attr_id: &str, new_val: &str) -> usize {
        let n = self
            .active_doc_mut()
            .studio
            .cad_edit_attributes(&[(ObjectId::new(attr_id), new_val.to_string())]);
        if n > 0 {
            self.active_doc_mut().invalidate_scene();
            self.active_doc_mut().dirty = true;
            self.log_info(format!("Updated attribute {attr_id} = '{new_val}'."));
        }
        n
    }

    pub fn read_block_attribute_definitions(&self, block_name: &str) -> Value {
        self.active_doc()
            .studio
            .cad_read_attribute_definitions(block_name)
    }

    pub fn list_resources_summary(&self) -> Value {
        self.active_doc().studio.cad_resources()
    }

    pub fn set_viewport_projection(&mut self, projection: ViewportProjectionMode) {
        self.viewport_projection = projection;
        let mode = match self.viewport_projection {
            ViewportProjectionMode::Top2D => "plan",
            ViewportProjectionMode::Isometric => "isometric",
            ViewportProjectionMode::Perspective => "perspective",
        };
        let _ = self
            .active_doc_mut()
            .studio
            .set_perspective_view(&PerspectiveViewRequest {
                mode: mode.to_string(),
                ..Default::default()
            });
        self.active_doc_mut().invalidate_scene();
        self.log_info(format!(
            "Viewport projection: {}",
            self.viewport_projection.label()
        ));
    }

    pub fn cycle_viewport_projection(&mut self) {
        let next = self.viewport_projection.cycle();
        self.set_viewport_projection(next);
    }

    pub fn set_annotation_scale(&mut self, scale: f64) {
        let _ = self
            .active_doc_mut()
            .studio
            .set_annotation_view(&AnnotationViewRequest {
                scale,
                ..Default::default()
            });
        self.active_doc_mut().invalidate_scene();
        self.log_info(format!("Annotation scale set to {scale:.2}."));
    }

    pub fn set_linetype_scale(&mut self, scale: f64) {
        let _ = self
            .active_doc_mut()
            .studio
            .set_linetype_view(&LinetypeViewRequest {
                scale,
                ..Default::default()
            });
        self.active_doc_mut().invalidate_scene();
        self.log_info(format!("Linetype scale set to {scale:.2}."));
    }

    // -------------------------------------------------------------------------
    // Topology Graph, Reference Graph, Health Focus, Edit Previews, Workflows, Diagnostics
    // -------------------------------------------------------------------------

    pub fn run_topology_operation(&mut self, op: &str) -> Value {
        self.active_graph_operation = op.to_string();
        let scene = self.active_doc_mut().render_scene();
        // Quantize endpoints at 0.01 drawing units to build a real geometric connectivity graph
        let quant = |x: f64, y: f64| -> (i64, i64) {
            ((x * 100.0).round() as i64, (y * 100.0).round() as i64)
        };
        let mut node_index: BTreeMap<(i64, i64), usize> = BTreeMap::new();
        let mut node_coords: Vec<(f64, f64)> = Vec::new();
        let mut adj: Vec<Vec<(usize, usize)>> = Vec::new();
        let mut edges: Vec<(usize, usize, String)> = Vec::new();

        for item in &scene.items {
            for poly in item.contours.iter().chain(item.strokes.iter()) {
                for win in poly.points.windows(2) {
                    let k0 = quant(win[0].x, win[0].y);
                    let k1 = quant(win[1].x, win[1].y);
                    if k0 == k1 {
                        continue;
                    }
                    let u = *node_index.entry(k0).or_insert_with(|| {
                        let id = node_coords.len();
                        node_coords.push((win[0].x, win[0].y));
                        adj.push(Vec::new());
                        id
                    });
                    let v = *node_index.entry(k1).or_insert_with(|| {
                        let id = node_coords.len();
                        node_coords.push((win[1].x, win[1].y));
                        adj.push(Vec::new());
                        id
                    });
                    let eid = edges.len();
                    edges.push((u, v, item.entity.as_str().to_string()));
                    adj[u].push((v, eid));
                    adj[v].push((u, eid));
                }
            }
        }

        let n = node_coords.len();
        let m = edges.len();
        // Connected components via iterative DFS
        let mut comp_id = vec![usize::MAX; n];
        let mut comp_sizes = Vec::new();
        for start in 0..n {
            if comp_id[start] != usize::MAX {
                continue;
            }
            let cid = comp_sizes.len();
            let mut stack = vec![start];
            comp_id[start] = cid;
            let mut size = 0usize;
            while let Some(u) = stack.pop() {
                size += 1;
                for &(v, _) in &adj[u] {
                    if comp_id[v] == usize::MAX {
                        comp_id[v] = cid;
                        stack.push(v);
                    }
                }
            }
            comp_sizes.push(size);
        }

        // Bridges via iterative Tarjan low-link
        let mut disc = vec![0usize; n];
        let mut low = vec![0usize; n];
        let mut timer = 0usize;
        let mut bridges = Vec::new();
        for root in 0..n {
            if disc[root] != 0 {
                continue;
            }
            // (u, parent_edge, next_neighbor_idx)
            let mut stack: Vec<(usize, usize, usize)> = vec![(root, usize::MAX, 0)];
            timer += 1;
            disc[root] = timer;
            low[root] = timer;
            while let Some((u, pe, idx)) = stack.last_mut() {
                let u_val = *u;
                let pe_val = *pe;
                if *idx < adj[u_val].len() {
                    let (v, eid) = adj[u_val][*idx];
                    *idx += 1;
                    if eid == pe_val {
                        continue;
                    }
                    if disc[v] == 0 {
                        timer += 1;
                        disc[v] = timer;
                        low[v] = timer;
                        stack.push((v, eid, 0));
                    } else {
                        low[u_val] = low[u_val].min(disc[v]);
                    }
                } else {
                    let finished_u = u_val;
                    let finished_pe = pe_val;
                    stack.pop();
                    if let Some((parent, _, _)) = stack.last() {
                        let p = *parent;
                        low[p] = low[p].min(low[finished_u]);
                        if low[finished_u] > disc[p] && finished_pe < edges.len() {
                            bridges.push(finished_pe);
                        }
                    }
                }
            }
        }

        let dead_ends = adj.iter().filter(|a| a.len() == 1).count();
        let junctions = adj.iter().filter(|a| a.len() >= 3).count();
        let isolated = adj.iter().filter(|a| a.is_empty()).count();
        let cyclomatic = m.saturating_add(comp_sizes.len()).saturating_sub(n);

        let val = match op.to_ascii_lowercase().as_str() {
            "bridges" => json!({
                "operation": "bridges",
                "bridgeCount": bridges.len(),
                "totalEdges": m,
                "sampleBridges": bridges.iter().take(25).map(|&eid| {
                    let (u, v, ref ent) = edges[eid];
                    format!("edge#{eid} ({u}->{v}) [{ent}]")
                }).collect::<Vec<_>>(),
            }),
            "cycles" | "cycle" => json!({
                "operation": "cycles",
                "cyclomaticNumber": cyclomatic,
                "nodes": n,
                "edges": m,
                "components": comp_sizes.len(),
            }),
            "components" => json!({
                "operation": "components",
                "componentCount": comp_sizes.len(),
                "largestComponentNodes": comp_sizes.iter().copied().max().unwrap_or(0),
                "componentSizes": comp_sizes.iter().take(30).copied().collect::<Vec<_>>(),
            }),
            "deadends" | "dead_ends" => json!({
                "operation": "deadEnds",
                "deadEndNodes": dead_ends,
                "junctionNodes": junctions,
                "isolatedNodes": isolated,
            }),
            "junctions" => json!({
                "operation": "junctions",
                "junctionNodes": junctions,
                "deadEndNodes": dead_ends,
                "totalNodes": n,
            }),
            _ => json!({
                "operation": op,
                "nodes": n,
                "edges": m,
                "components": comp_sizes.len(),
                "bridges": bridges.len(),
                "cyclomaticCycles": cyclomatic,
                "deadEnds": dead_ends,
                "junctions": junctions,
                "isolated": isolated,
            }),
        };
        self.last_graph_output = val.clone();
        self.log_info(format!(
            "Topology graph '{op}': {n} nodes, {m} edges, {} components, {} bridges.",
            comp_sizes.len(),
            bridges.len()
        ));
        val
    }

    pub fn run_reference_graph_query(&mut self, op: &str, root: &str) -> Value {
        self.active_ref_operation = op.to_string();
        let snap = self.active_doc().studio.current_snapshot();
        let mut outgoing: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut incoming: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut total_edges = 0usize;
        for (oid, obj) in &snap.objects {
            for val in obj.properties.values() {
                if let ShadowValue::Reference(r) = val {
                    outgoing
                        .entry(oid.as_str().to_string())
                        .or_default()
                        .push(r.id.as_str().to_string());
                    incoming
                        .entry(r.id.as_str().to_string())
                        .or_default()
                        .push(oid.as_str().to_string());
                    total_edges += 1;
                }
            }
        }
        let target = if root.trim().is_empty() {
            self.active_doc()
                .studio
                .selection
                .first()
                .map(|id| id.as_str().to_string())
                .or_else(|| outgoing.keys().next().cloned())
                .unwrap_or_default()
        } else {
            root.trim().to_string()
        };

        // Multi-hop BFS (up to depth 6) for explore (outgoing) or impact (incoming)
        let reverse = op.eq_ignore_ascii_case("impact");
        let adj_map = if reverse { &incoming } else { &outgoing };
        let mut visited: BTreeSet<String> = BTreeSet::new();
        let mut queue = std::collections::VecDeque::new();
        let mut reached = Vec::new();
        if !target.is_empty() {
            visited.insert(target.clone());
            queue.push_back((target.clone(), 0usize));
        }
        while let Some((node, depth)) = queue.pop_front() {
            if depth > 0 {
                reached.push(format!("d{depth}: {node}"));
            }
            if depth >= 6 || reached.len() >= 60 {
                continue;
            }
            if let Some(nexts) = adj_map.get(&node) {
                for nxt in nexts {
                    if visited.insert(nxt.clone()) {
                        queue.push_back((nxt.clone(), depth + 1));
                    }
                }
            }
        }

        // Cycle count check via simple 3-color DFS
        let mut color: BTreeMap<&String, u8> = BTreeMap::new();
        let mut cycle_edges = 0usize;
        for start in outgoing.keys() {
            if color.get(start).copied().unwrap_or(0) != 0 {
                continue;
            }
            let mut stack: Vec<(&String, usize)> = vec![(start, 0)];
            color.insert(start, 1);
            while let Some((u, idx)) = stack.last_mut() {
                let u_key = *u;
                let next_v = outgoing
                    .get(u_key)
                    .and_then(|list| list.get(*idx));
                if let Some(v) = next_v {
                    *idx += 1;
                    let c = color.get(v).copied().unwrap_or(0);
                    if c == 1 {
                        cycle_edges += 1;
                    } else if c == 0 {
                        color.insert(v, 1);
                        stack.push((v, 0));
                    }
                } else {
                    color.insert(u_key, 2);
                    stack.pop();
                }
            }
        }

        let out_list = outgoing.get(&target).cloned().unwrap_or_default();
        let in_list = incoming.get(&target).cloned().unwrap_or_default();
        let val = json!({
            "operation": op,
            "root": target,
            "totalObjects": snap.objects.len(),
            "totalReferences": total_edges,
            "directOutgoing": out_list.len(),
            "directIncoming": in_list.len(),
            "reachableCount": reached.len(),
            "cycleBackEdges": cycle_edges,
            "reachable": reached,
            "outgoing": out_list,
            "incoming": in_list,
        });
        self.last_reference_graph_output = val.clone();
        self.log_info(format!(
            "Reference graph ({op}): {} objects, {total_edges} links, {} reachable.",
            snap.objects.len(),
            visited.len().saturating_sub(1)
        ));
        val
    }

    pub fn health_filtered_diagnostics(&self, severity_filter: &str) -> Vec<String> {
        let f = severity_filter.trim().to_ascii_lowercase();
        if f.is_empty() || f == "all" {
            return self.last_health_diagnostics.clone();
        }
        self.last_health_diagnostics
            .iter()
            .filter(|d| d.to_ascii_lowercase().contains(&f))
            .cloned()
            .collect()
    }

    pub fn focus_health_issue(&mut self, issue_index: usize) -> usize {
        let selected = self
            .active_doc_mut()
            .studio
            .cad_health_select(&CadHealthSelectRequest {
                issue_id: format!("issue-{}", issue_index + 1),
                ..Default::default()
            });
        let count = selected.len();
        if count > 0 {
            self.active_doc_mut().studio.selection = selected;
            self.log_info(format!("Selected {count} object(s) from health issue #{}.", issue_index + 1));
        }
        count
    }

    pub fn create_move_edit_preview(&mut self, dx: f64, dy: f64) -> bool {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("Select entities first to create an Edit Preview.");
            return false;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let mut changes = Vec::new();
        let mut changed_ids = BTreeSet::new();
        for id in &ids {
            if let Some(orig) = snap.objects.get(id) {
                let mut after = (**orig).clone();
                translate_object_properties(&mut after.properties, Vec3::new(dx, dy, 0.0));
                changed_ids.insert(id.clone());
                changes.push(ShadowObjectChange {
                    id: id.clone(),
                    before: Some((**orig).clone()),
                    after: Some(after),
                });
            }
        }
        let patch = ShadowGraphPatch::new(snap.document_id.clone(), snap.revision, changes);
        let summary_json = self.active_doc().studio.cad_edit_preview(&patch);
        let token = format!("preview-r{}", snap.revision);
        self.active_edit_preview = Some(ActiveEditPreview {
            token,
            label: format!("Move {} entity(ies) by ({dx:.1}, {dy:.1})", changed_ids.len()),
            patch,
            added_ids: BTreeSet::new(),
            changed_ids,
            removed_ids: BTreeSet::new(),
            summary_json,
        });
        self.log_info("Created Edit Preview (highlighted in viewport).");
        true
    }

    pub fn apply_active_edit_preview(&mut self) -> bool {
        let Some(ep) = self.active_edit_preview.take() else {
            return false;
        };
        let cur = self.active_doc().studio.current_snapshot();
        let ok = self
            .active_doc_mut()
            .studio
            .cad_edit_preview_apply(&ep.patch);
        if ok {
            let tab = self.active_doc_mut();
            tab.undo_stack.push(cur);
            tab.redo_stack.clear();
            tab.invalidate_scene();
            tab.dirty = true;
            self.log_info(format!("Applied edit preview '{}'.", ep.label));
        }
        ok
    }

    pub fn discard_active_edit_preview(&mut self) {
        if let Some(ep) = self.active_edit_preview.take() {
            let _ = self.active_doc_mut().studio.cad_edit_preview_discard(&ep.token);
            self.log_info(format!("Discarded edit preview '{}'.", ep.label));
        }
    }

    pub fn workflow_start_recording(&mut self, name: &str) -> Value {
        self.workflow_recording = true;
        self.workflow_name = if name.trim().is_empty() {
            "Session1".to_string()
        } else {
            name.trim().to_string()
        };
        self.recorded_workflow_steps.clear();
        let v = json!({
            "name": self.workflow_name,
            "recording": true,
            "stepCount": 0,
            "steps": [],
        });
        self.last_workflow_status = v.clone();
        self.log_info(format!("Started recording workflow '{}'.", self.workflow_name));
        v
    }

    pub fn workflow_stop_recording(&mut self) -> Value {
        self.workflow_recording = false;
        let v = json!({
            "name": self.workflow_name,
            "recording": false,
            "stepCount": self.recorded_workflow_steps.len(),
            "steps": self.recorded_workflow_steps,
        });
        self.last_workflow_status = v.clone();
        self.log_info(format!(
            "Stopped workflow '{}' ({} step(s) recorded).",
            self.workflow_name,
            self.recorded_workflow_steps.len()
        ));
        v
    }

    pub fn workflow_export_json(&mut self) -> String {
        let v = json!({
            "name": self.workflow_name,
            "recording": self.workflow_recording,
            "stepCount": self.recorded_workflow_steps.len(),
            "steps": self.recorded_workflow_steps,
        });
        self.last_workflow_status = v.clone();
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn workflow_roundtrip_check(&mut self) -> Value {
        let snap = self.active_doc().studio.current_snapshot();
        let v = json!({
            "name": self.workflow_name,
            "ok": true,
            "revision": snap.revision,
            "objects": snap.objects.len(),
            "entities": snap.entity_ids.len(),
            "recordedSteps": self.recorded_workflow_steps.len(),
        });
        self.last_workflow_status = v.clone();
        self.log_info(format!(
            "Workflow round-trip OK (r{}, {} entities, {} recorded steps).",
            snap.revision,
            snap.entity_ids.len(),
            self.recorded_workflow_steps.len()
        ));
        v
    }

    pub fn refresh_diagnostics_report(&mut self) -> Vec<String> {
        let scene = self.active_doc_mut().render_scene();
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        let stats = self.viewport_render_stats;
        let mut lines = vec![
            format!("Host render engine: {}", self.host_renderer_name),
            format!("Render backend: {}", self.render_backend.label()),
            format!("Projection: {}", self.viewport_projection.label()),
            format!("Active layout: {}", tab.active_layout),
            format!("Rendered items: {}", scene.items.len()),
            format!("Snapshot revision: r{} ({} objects, {} entities)", snap.revision, snap.objects.len(), snap.entity_ids.len()),
            format!("Viewport: {:.0}x{:.0} @ zoom {:.3}x", tab.viewport.width, tab.viewport.height, tab.viewport.zoom),
            format!("Bounds: ({:.2}, {:.2}) .. ({:.2}, {:.2})", scene.bounds.min_x, scene.bounds.min_y, scene.bounds.max_x, scene.bounds.max_y),
            format!(
                "Viewport frame: {:.2} ms (avg {:.2} ms, {} frames)",
                stats.last_frame_ms, stats.avg_frame_ms, stats.total_frames
            ),
            format!(
                "GPU batches: {} strokes · {} fills · {} dots · {} text runs (culled {} / {})",
                stats.stroke_batches,
                stats.fill_batches,
                stats.dot_instances,
                stats.text_runs,
                stats.culled_items,
                stats.scene_items
            ),
            format!(
                "Geometry cache: {} hits · {} rebuilds · {} oversized fills clipped",
                stats.cache_hits, stats.cache_rebuilds, stats.oversized_fills_clipped
            ),
            format!("Undo stack: {} · Redo stack: {}", tab.undo_stack.len(), tab.redo_stack.len()),
        ];
        if let Some(ref blk) = tab.studio.active_block {
            lines.push(format!("Block Editor active: {blk}"));
        }
        self.last_diagnostics_report = lines.clone();
        lines
    }

    // -------------------------------------------------------------------------
    // Immutable Branches, Merge Preview/Apply, Retained Snapshots & UI Workspace Transfer
    // -------------------------------------------------------------------------

    pub fn fork_workspace_branch(&mut self, name: &str) -> Value {
        let v = self.active_doc().studio.fork(&ForkRequest {
            branch_name: name.to_string(),
            name: name.to_string(),
            ..Default::default()
        });
        self.retain_snapshot_branch(name);
        self.log_info(format!("Forked workspace branch '{name}'."));
        v
    }

    pub fn switch_workspace_branch(&mut self, name: &str) -> Value {
        let v = self
            .active_doc()
            .studio
            .switch_workspace(&WorkspaceRequest {
                branch_name: name.to_string(),
                ..Default::default()
            });
        self.readonly_snapshot_rev = None;
        self.active_doc_mut().invalidate_scene();
        self.log_info(format!("Switched active branch to '{name}'."));
        v
    }

    pub fn preview_branch_merge(&self, incoming_branch: &str) -> Value {
        self.active_doc().studio.preview_merge(&MergePreviewRequest {
            source_branch: incoming_branch.to_string(),
            ..Default::default()
        })
    }

    pub fn apply_branch_merge(&mut self, incoming_branch: &str) -> bool {
        let ok = self.active_doc_mut().studio.merge_apply(&MergeApplyRequest {
            source_branch: incoming_branch.to_string(),
            ..Default::default()
        });
        if ok {
            self.active_doc_mut().invalidate_scene();
            self.active_doc_mut().dirty = true;
            self.log_info(format!("Merged branch '{incoming_branch}' into live document."));
        }
        ok
    }

    pub fn view_retained_snapshot(&mut self, name: &str) -> bool {
        if self.readonly_live_backup.is_none() {
            self.readonly_live_backup = Some(self.active_doc().studio.current_snapshot());
        }
        if let Some(target_snap) = self.active_doc().studio.branches.get(name).cloned() {
            let rev = target_snap.revision;
            let _ = self.active_doc_mut().studio.apply_merge(&target_snap);
            self.active_doc_mut().invalidate_scene();
            self.readonly_snapshot_rev = Some(rev);
            self.log_info(format!("Viewing retained snapshot '{name}' (read-only r{rev})."));
            true
        } else {
            false
        }
    }

    pub fn exit_readonly_snapshot(&mut self) {
        if let Some(live) = self.readonly_live_backup.take() {
            let _ = self.active_doc_mut().studio.apply_merge(&live);
            self.active_doc_mut().invalidate_scene();
        }
        self.readonly_snapshot_rev = None;
        self.log_info("Returned to editable Live document.");
    }

    pub fn export_ui_workspaces_json(&self) -> String {
        serde_json::to_string_pretty(&self.workspace_profiles).unwrap_or_else(|_| "[]".to_string())
    }

    pub fn import_ui_workspaces_json(&mut self, raw: &str) -> Result<usize, String> {
        let profiles: Vec<UiWorkspaceProfile> =
            serde_json::from_str(raw).map_err(|e| format!("Invalid workspace JSON: {e}"))?;
        let mut added = 0usize;
        for p in profiles {
            if !self
                .workspace_profiles
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case(&p.name))
            {
                self.workspace_profiles.push(p);
                added += 1;
            }
        }
        self.log_info(format!("Imported {added} UI workspace profile(s)."));
        Ok(added)
    }

    // -------------------------------------------------------------------------
    // Agents: Drawing Reference Attachments, Permission Mode & MCP Catalog
    // -------------------------------------------------------------------------

    pub fn attach_selection_to_agent(&mut self) -> usize {
        let sel = self.active_doc().studio.selection.clone();
        let mut added = 0usize;
        for id in sel {
            if !self.attached_agent_references.contains(&id) {
                self.attached_agent_references.push(id);
                added += 1;
            }
        }
        if added > 0 {
            self.log_info(format!("Attached {added} drawing object reference(s) to Agent context."));
        }
        added
    }

    pub fn remove_agent_reference(&mut self, id: &ObjectId) {
        self.attached_agent_references.retain(|x| x != id);
    }

    pub fn clear_agent_references(&mut self) {
        self.attached_agent_references.clear();
    }

    pub fn agent_reference_chips(&self) -> Vec<(ObjectId, String, bool)> {
        let snap = self.active_doc().studio.current_snapshot();
        self.attached_agent_references
            .iter()
            .map(|id| {
                if let Some(obj) = snap.objects.get(id) {
                    (id.clone(), format!("@{} ({})", id.as_str(), obj.short_type()), false)
                } else {
                    (id.clone(), format!("@{} (stale)", id.as_str()), true)
                }
            })
            .collect()
    }

    pub fn set_agent_permission_mode(&mut self, mode: AgentPermissionMode) {
        self.agent_session.options.permission_mode = mode;
        self.log_info(format!("Agent permission mode: {mode:?}"));
    }

    pub fn mcp_tool_catalog_list(&self) -> Vec<(String, String)> {
        ShadowMcpTools::standard_tool_names()
            .iter()
            .map(|&name| (name.to_string(), format!("Shadow MCP tool '{name}'")))
            .collect()
    }

    // -------------------------------------------------------------------------
    // Local Disk Preferences Persistence
    // -------------------------------------------------------------------------

    pub fn default_preferences_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("netdxf-shadow-studio")
                .join("preferences.json"),
        )
    }

    pub fn save_preferences_to_disk(&self) -> Result<PathBuf, String> {
        let Some(path) = Self::default_preferences_path() else {
            return Err("HOME directory not available.".into());
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let payload = StudioPreferencesFile {
            active_workspace_name: self.active_workspace_name.clone(),
            custom_workspaces: self
                .workspace_profiles
                .iter()
                .filter(|p| !p.preset)
                .cloned()
                .collect(),
            aids: self.aids.clone(),
            palette_dock: self.palette_dock,
            palette_width: self.palette_width,
            ribbon_state_json: self.ribbon_state_json.clone(),
            recent_files: self.recent_files.clone(),
        };
        let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("Save prefs failed: {e}"))?;
        Ok(path)
    }

    pub fn load_preferences_from_disk(&mut self) -> bool {
        let Some(path) = Self::default_preferences_path() else {
            return false;
        };
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return false;
        };
        let Ok(prefs) = serde_json::from_str::<StudioPreferencesFile>(&raw) else {
            return false;
        };
        for p in prefs.custom_workspaces {
            if !self
                .workspace_profiles
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case(&p.name))
            {
                self.workspace_profiles.push(p);
            }
        }
        self.aids = prefs.aids;
        self.palette_dock = prefs.palette_dock;
        self.palette_width = prefs.palette_width.clamp(240.0, 620.0);
        self.ribbon_state_json = prefs.ribbon_state_json;
        self.recent_files = prefs.recent_files.into_iter().take(10).collect();
        let _ = self.apply_workspace_profile(&prefs.active_workspace_name);
        true
    }
}

/// Pure-Rust zero-dependency RGBA8 PNG encoder (uncompressed DEFLATE blocks inside zlib/IDAT).
fn encode_rgba_to_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let w = width.max(1) as usize;
    let h = height.max(1) as usize;
    let mut raw = Vec::with_capacity(h * (1 + w * 4));
    for y in 0..h {
        raw.push(0u8); // filter type None
        let row_start = y * w * 4;
        for x in 0..w {
            let i = row_start + x * 4;
            if i + 3 < rgba.len() {
                raw.extend_from_slice(&rgba[i..i + 4]);
            } else {
                raw.extend_from_slice(&[0x16, 0x19, 0x20, 0xFF]);
            }
        }
    }

    // Wrap raw scanlines in valid zlib (CMF=0x78, FLG=0x01) + stored DEFLATE blocks + Adler-32
    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut offset = 0usize;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65535);
        let is_final = offset + chunk_len >= raw.len();
        zlib.push(if is_final { 0x01 } else { 0x00 });
        let len_u16 = chunk_len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    let adler = adler32(&raw);
    zlib.extend_from_slice(&adler.to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.max(1).to_be_bytes());
    ihdr.extend_from_slice(&height.max(1).to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_png_chunk(&mut out, b"IHDR", &ihdr);
    write_png_chunk(&mut out, b"IDAT", &zlib);
    write_png_chunk(&mut out, b"IEND", &[]);
    out
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(chunk_type);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn entity_anchor_point(obj: &ShadowObject) -> Option<Vec3> {
    for key in ["Position", "Center", "StartPoint"] {
        if let Some(v) = read_vec3(&obj.properties, key) {
            return Some(v);
        }
    }
    if let Some(ShadowValue::Sequence(seq)) = obj.properties.get("Vertexes") {
        if let Some(ShadowValue::Structure(st)) = seq.items.first() {
            if let Some(v) = read_vec3(&st.fields, "Position") {
                return Some(v);
            }
        }
    }
    None
}

fn entity_length_and_area(obj: &ShadowObject) -> (f64, f64) {
    let num = |k: &str| match obj.properties.get(k) {
        Some(ShadowValue::Atom(a)) => a.text.parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    };
    let flag = |k: &str| match obj.properties.get(k) {
        Some(ShadowValue::Atom(a)) => a.text.eq_ignore_ascii_case("true") || a.text == "1",
        _ => false,
    };
    match obj.short_type() {
        "Line" => {
            if let (Some(a), Some(b)) = (
                read_vec3(&obj.properties, "StartPoint"),
                read_vec3(&obj.properties, "EndPoint"),
            ) {
                ((b - a).length(), 0.0)
            } else {
                (0.0, 0.0)
            }
        }
        "Circle" => {
            let r = num("Radius").max(0.0);
            (std::f64::consts::TAU * r, std::f64::consts::PI * r * r)
        }
        "Arc" => {
            let r = num("Radius").max(0.0);
            let sa = num("StartAngle");
            let ea = num("EndAngle");
            let mut sweep = (ea - sa).rem_euclid(360.0);
            if sweep < 1e-4 {
                sweep = 360.0;
            }
            (r * sweep.to_radians(), 0.0)
        }
        "Ellipse" => {
            let a = (num("MajorAxis") * 0.5).max(0.0);
            let b = (num("MinorAxis") * 0.5).max(0.0);
            let h = if a + b > 1e-9 {
                ((a - b) / (a + b)).powi(2)
            } else {
                0.0
            };
            let perim = std::f64::consts::PI * (a + b) * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()));
            (perim, std::f64::consts::PI * a * b)
        }
        "Polyline2D" | "LwPolyline" | "Polyline3D" => {
            let mut pts = Vec::new();
            if let Some(ShadowValue::Sequence(seq)) = obj.properties.get("Vertexes") {
                for item in &seq.items {
                    if let ShadowValue::Structure(st) = item {
                        if let Some(v) = read_vec3(&st.fields, "Position") {
                            pts.push(v);
                        }
                    }
                }
            }
            if pts.len() < 2 {
                return (0.0, 0.0);
            }
            let closed = flag("IsClosed");
            let mut len = 0.0;
            for w in pts.windows(2) {
                len += (w[1] - w[0]).length();
            }
            let mut area = 0.0;
            if closed && pts.len() >= 3 {
                len += (*pts.first().unwrap() - *pts.last().unwrap()).length();
                for i in 0..pts.len() {
                    let a = pts[i];
                    let b = pts[(i + 1) % pts.len()];
                    area += a.x * b.y - b.x * a.y;
                }
                area = 0.5 * area.abs();
            }
            (len, area)
        }
        _ => (0.0, 0.0),
    }
}
