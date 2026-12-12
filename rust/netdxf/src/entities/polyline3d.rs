use crate::bounding_rectangle::BoundingRectangle;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::entity_object::{EntityCommon, EntityObject};
use crate::entities::entity_type::EntityType;
use crate::entities::line::Line;
use crate::entities::polyline2d::PolylineSmoothType;
use crate::entities::spline::Spline;
use crate::matrix3::Matrix3;
use crate::vector3::Vector3;

/// Represents a DXF 3D polyline (`POLYLINE` + `VERTEX` + `SEQEND`).
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline3D {
    pub common: EntityCommon,
    pub vertexes: Vec<Vector3>,
    pub spline_fit_vertexes: Vec<Vector3>,
    pub is_spline_fit: bool,
    pub is_closed: bool,
    pub smooth_type: PolylineSmoothType,
    pub linetype_generation: bool,
    pub end_sequence_handle: Option<String>,
}

impl Polyline3D {
    pub const DEFAULT_SPLINE_SEGS: i16 = 8;
    pub const MAXIMUM_CONVERTED_VERTICES: usize = 1_000_000;
    pub const MAXIMUM_EXPLODED_SEGMENTS: usize = 1_000_000;

    pub fn new(vertexes: Vec<Vector3>, is_closed: bool) -> Self {
        Self {
            common: EntityCommon::new(EntityType::Polyline3D, DxfObjectCode::POLYLINE),
            vertexes,
            spline_fit_vertexes: Vec::new(),
            is_spline_fit: false,
            is_closed,
            smooth_type: PolylineSmoothType::NoSmooth,
            linetype_generation: false,
            end_sequence_handle: None,
        }
    }

    pub fn insert_vertex(&mut self, index: usize, vertex: Vector3) {
        let idx = index.min(self.vertexes.len());
        self.vertexes.insert(idx, vertex);
    }

    pub fn move_vertex(&mut self, index: usize, delta: Vector3) -> bool {
        if let Some(v) = self.vertexes.get_mut(index) {
            *v += delta;
            true
        } else {
            false
        }
    }

    pub fn set_vertex(&mut self, index: usize, vertex: Vector3) -> bool {
        if let Some(v) = self.vertexes.get_mut(index) {
            *v = vertex;
            true
        } else {
            false
        }
    }

    pub fn remove_vertex_at(&mut self, index: usize) -> Option<Vector3> {
        if index < self.vertexes.len() {
            Some(self.vertexes.remove(index))
        } else {
            None
        }
    }

    #[inline]
    pub fn end_sequence_record(&self) -> Option<&str> {
        self.end_sequence_handle.as_deref()
    }

    #[inline]
    pub fn vertex_records(&self) -> &[Vector3] {
        &self.vertexes
    }

    pub fn to_polyline2d(&self, precision: usize) -> crate::entities::polyline2d::Polyline2D {
        let pts = self
            .polygonal_vertexes(precision)
            .into_iter()
            .map(|v| v.to_vector2());
        crate::entities::polyline2d::Polyline2D::from_points(pts, self.is_closed)
    }

    /// Computes polygonal vertices, applying quadratic/cubic/bezier smoothing when `smooth_type` is set.
    pub fn polygonal_vertexes(&self, precision: usize) -> Vec<Vector3> {
        if self.vertexes.is_empty() && !self.spline_fit_vertexes.is_empty() {
            return self.spline_fit_vertexes.clone();
        }
        if self.vertexes.len() < 2 || self.smooth_type == PolylineSmoothType::NoSmooth {
            return self.vertexes.clone();
        }
        let degree = match self.smooth_type {
            PolylineSmoothType::Quadratic => 2,
            PolylineSmoothType::Cubic | PolylineSmoothType::Bezier => 3,
            PolylineSmoothType::NoSmooth => 1,
        };
        if self.vertexes.len() <= degree as usize {
            return self.vertexes.clone();
        }
        let mut pts = self.vertexes.clone();
        if self.is_closed {
            pts.push(self.vertexes[0]);
        }
        let spline = Spline::from_control_points(pts, degree, false);
        let samples = (precision.max(2) * self.vertexes.len()).min(Self::MAXIMUM_CONVERTED_VERTICES);
        spline.polygonal_vertexes(samples)
    }

    /// Explodes the 3D polyline into individual `Line` entities.
    pub fn explode(&self) -> Vec<EntityObject> {
        let using_fitted_only = self.vertexes.is_empty() && !self.spline_fit_vertexes.is_empty();
        let pts = if using_fitted_only {
            self.spline_fit_vertexes.clone()
        } else if self.smooth_type == PolylineSmoothType::NoSmooth {
            self.vertexes.clone()
        } else {
            self.polygonal_vertexes(Self::DEFAULT_SPLINE_SEGS as usize)
        };
        let n = pts.len();
        if n < 2 {
            return Vec::new();
        }
        let segs = if self.is_closed
            && (using_fitted_only || self.smooth_type == PolylineSmoothType::NoSmooth)
        {
            n
        } else {
            n - 1
        }
        .min(Self::MAXIMUM_EXPLODED_SEGMENTS);
        let mut out = Vec::with_capacity(segs);
        for i in 0..segs {
            let mut line = Line::new(pts[i], pts[(i + 1) % n]);
            line.common.layer = self.common.layer.clone();
            line.common.color = self.common.color;
            line.common.linetype = self.common.linetype.clone();
            out.push(EntityObject::Line(Box::new(line)));
        }
        out
    }

    pub fn reverse(&mut self) {
        self.vertexes.reverse();
        self.spline_fit_vertexes.reverse();
    }

    pub fn transform_by(&mut self, transformation: Matrix3, translation: Vector3) {
        for v in &mut self.vertexes {
            *v = transformation * *v + translation;
        }
        for v in &mut self.spline_fit_vertexes {
            *v = transformation * *v + translation;
        }
    }

    pub fn bounding_rectangle(&self) -> Option<BoundingRectangle> {
        let verts = if !self.vertexes.is_empty() {
            &self.vertexes
        } else {
            &self.spline_fit_vertexes
        };
        BoundingRectangle::from_points(verts.iter().map(|v| v.to_vector2()))
    }
}
