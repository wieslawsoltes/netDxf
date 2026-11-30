#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::f64::consts::TAU;

/// Drawing unit conversion factors (millimeters per unit).
pub struct DrawingUnitConversion;

impl DrawingUnitConversion {
    pub fn factor(insunits: i32) -> f64 {
        Self::meters_per_unit(insunits)
    }

    /// Conversion multiplier from `source_units` into `target_units` (returns `1.0` when either is Unitless `0`).
    pub fn convert_factor(source_units: i32, target_units: i32) -> f64 {
        if source_units <= 0 || target_units <= 0 || source_units == target_units {
            return 1.0;
        }
        let src = Self::meters_per_unit(source_units);
        let dst = Self::meters_per_unit(target_units);
        if src > 0.0 && dst > 0.0 {
            src / dst
        } else {
            1.0
        }
    }

    pub fn meters_per_unit(insunits: i32) -> f64 {
        match insunits {
            1 => 0.0254,             // Inches
            2 => 0.3048,             // Feet
            3 => 1609.344,           // Miles
            4 => 0.001,              // Millimeters
            5 => 0.01,               // Centimeters
            6 => 1.0,                // Meters
            7 => 1000.0,             // Kilometers
            8 => 0.000_000_025_4,    // Microinches
            9 => 0.000_025_4,        // Mils
            10 => 0.9144,            // Yards
            11 => 1e-10,             // Angstroms
            12 => 1e-9,              // Nanometers
            13 => 1e-6,              // Microns
            14 => 0.1,               // Decimeters
            15 => 10.0,              // Decameters
            16 => 100.0,             // Hectometers
            17 => 1e9,               // Gigameters
            21 => 1200.0 / 3937.0,   // US Survey Feet
            22 => 100.0 / 3937.0,    // US Survey Inch
            23 => 3600.0 / 3937.0,   // US Survey Yard
            24 => 5280.0 * 1200.0 / 3937.0, // US Survey Mile
            _ => 1.0,
        }
    }
}

