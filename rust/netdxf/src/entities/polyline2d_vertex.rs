use crate::vector2::Vector2;

/// Represents a vertex of a `Polyline2D` (`LWPOLYLINE`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Polyline2DVertex {
    pub position: Vector2,
    pub start_width: f64,
    pub end_width: f64,
    pub bulge: f64,
    pub identifier: i32,
}

impl Polyline2DVertex {
    #[inline]
    pub const fn new(x: f64, y: f64) -> Self {
        Self {
            position: Vector2::new(x, y),
            start_width: 0.0,
            end_width: 0.0,
            bulge: 0.0,
            identifier: 0,
        }
    }

    #[inline]
    pub const fn with_bulge(x: f64, y: f64, bulge: f64) -> Self {
        Self {
            position: Vector2::new(x, y),
            start_width: 0.0,
            end_width: 0.0,
            bulge,
            identifier: 0,
        }
    }

    #[inline]
    pub const fn from_position(position: Vector2) -> Self {
        Self {
            position,
            start_width: 0.0,
            end_width: 0.0,
            bulge: 0.0,
            identifier: 0,
        }
    }

    #[inline]
    pub fn start_width_override(&self) -> Option<f64> {
        (self.start_width > 0.0).then_some(self.start_width)
    }

    #[inline]
    pub fn end_width_override(&self) -> Option<f64> {
        (self.end_width > 0.0).then_some(self.end_width)
    }

    #[inline]
    pub fn vertex_identifier(&self) -> i32 {
        self.identifier
    }
}
