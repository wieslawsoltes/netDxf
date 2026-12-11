use crate::{CadContour, CadGeometry, Curve3, IEntityProjector, LineCurve};
use netdxf_shadow::{ObjectId, ShadowSnapshot, Vec3};

/// Projects paper-space `Viewport` frame rectangles into presentation-only [`CadGeometry`]
/// (`ViewportEntityProjector.cs`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ViewportEntityProjector;

impl IEntityProjector for ViewportEntityProjector {
    fn project(&self, snapshot: &ShadowSnapshot, entity_id: &ObjectId) -> Option<CadGeometry> {
        let entity = snapshot.read(entity_id.clone());
        if !entity.exists() || entity.type_name() != "Viewport" {
            return None;
        }
        if entity.field("ClippingBoundary").exists() {
            return Some(CadGeometry::default());
        }
        let center = entity.field("Center").vector(Vec3::ZERO);
        let half_w = entity.field("Width").number(0.0) * 0.5;
        let half_h = entity.field("Height").number(0.0) * 0.5;
        if half_w <= 0.0 || half_h <= 0.0 || !(half_w + half_h).is_finite() || !center.is_finite() {
            return Some(CadGeometry::default());
        }
        let pts = [
            Vec3::xy(center.x - half_w, center.y - half_h),
            Vec3::xy(center.x + half_w, center.y - half_h),
            Vec3::xy(center.x + half_w, center.y + half_h),
            Vec3::xy(center.x - half_w, center.y + half_h),
        ];
        let mut curves = Vec::with_capacity(4);
        for i in 0..4 {
            curves.push(Curve3::Line(LineCurve {
                a: pts[i],
                b: pts[(i + 1) % 4],
            }));
        }
        Some(CadGeometry {
            contours: vec![CadContour {
                curves,
                closed: true,
                restart_linetype_at_curves: false,
            }],
            ..Default::default()
        })
    }
}
