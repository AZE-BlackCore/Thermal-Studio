//! Explicit unit conversion. IR stores mm/°C/W; the solver works in SI.

pub const MM_TO_M: f64 = 1.0e-3;
pub const UM_TO_M: f64 = 1.0e-6;
pub const CM2_TO_M2: f64 = 1.0e-4;
pub const KELVIN_OFFSET: f64 = 273.15;

pub fn mm_to_m(v: f64) -> f64 {
    v * MM_TO_M
}

pub fn m2_from_mm2(v: f64) -> f64 {
    v * MM_TO_M * MM_TO_M
}

pub fn c_to_k(v: f64) -> f64 {
    v + KELVIN_OFFSET
}

pub fn k_to_c(v: f64) -> f64 {
    v - KELVIN_OFFSET
}

/// Stefan–Boltzmann constant, W/(m²·K⁴).
pub const SIGMA: f64 = 5.670_374_4e-8;

/// Linearized radiation coefficient around mean temperature `t_mean_k`.
pub fn h_rad_linear(emissivity: f64, t_mean_k: f64) -> f64 {
    4.0 * emissivity * SIGMA * t_mean_k.powi(3)
}

/// Natural-convection correlation used when no measured h is supplied.
///
/// Vertical plate, air, laminar: `h = 1.42 * (ΔT / L)^0.25` after the
/// simplified Churchill–Chu form. It is an estimate and must be labelled.
pub fn h_natural_vertical(delta_t_k: f64, length_m: f64) -> f64 {
    if delta_t_k <= 0.0 || length_m <= 0.0 {
        return 0.0;
    }
    1.42 * (delta_t_k / length_m).powf(0.25)
}

/// Forced convection, air: `h = 7.8 * v^0.78` (MSL correlation).
pub fn h_forced(v_m_s: f64) -> f64 {
    if v_m_s <= 0.0 {
        return 0.0;
    }
    7.8 * v_m_s.powf(0.78)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radiation_linearization_matches_hand_calc() {
        let h = h_rad_linear(0.9, 330.0);
        assert!((h - 7.336).abs() < 0.05, "h={h}");
    }

    #[test]
    fn forced_convection_reference_point() {
        assert!((h_forced(1.0) - 7.8).abs() < 1.0e-12);
    }
}
