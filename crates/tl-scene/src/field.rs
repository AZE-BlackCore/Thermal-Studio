//! Field colouring and surface sampling.
//!
//! FieldCraft's renderer keeps field display separate from geometry: a scalar value becomes a
//! colour band, and the same scene can be drawn by a GPU viewport or the CPU rasterizer. Thermal
//! Studio only needs the surface half today. The rules here mirror that split: `field.csv` is
//! sampled on the board plane and turned into per-vertex colour, while the header carries the
//! legend metadata so any future viewport (WebGL2 or wgpu) draws the same range.

use std::collections::HashMap;

const STOPS: [[f32; 3]; 6] = [
    [0.145, 0.388, 0.922], // blue
    [0.133, 0.780, 0.847], // cyan
    [0.341, 0.827, 0.557], // green
    [0.957, 0.827, 0.365], // yellow
    [0.941, 0.541, 0.235], // orange
    [0.937, 0.278, 0.435], // red
];

#[derive(Clone, Debug)]
pub struct SurfaceField {
    pub xs: Vec<f64>,
    pub zs: Vec<f64>,
    pub values: Vec<Option<f64>>,
    pub min_c: f64,
    pub max_c: f64,
    pub source: String,
}

impl SurfaceField {
    /// Read the solver's `x_mm,z_mm,y_mm,t_c` CSV. For each XY cell keep the sample nearest the
    /// board top (`surface_y`, usually the board thickness): that is the board surface, not a
    /// component's top or the bottom copper layer.
    pub fn from_csv(path: &str, surface_y: f64) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("读取温度场失败 {}: {error}", path))?;
        let mut samples: HashMap<(i64, i64), (f64, f64)> = HashMap::new();
        for line in text.lines().skip(1) {
            let mut parts = line.split(',');
            let (Some(x), Some(z), Some(y), Some(t)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let (Ok(x), Ok(z), Ok(y), Ok(t)) = (
                x.trim().parse::<f64>(),
                z.trim().parse::<f64>(),
                y.trim().parse::<f64>(),
                t.trim().parse::<f64>(),
            ) else {
                continue;
            };
            if !(x.is_finite() && z.is_finite() && y.is_finite() && t.is_finite()) {
                continue;
            }
            let key = ((x * 1000.0).round() as i64, (z * 1000.0).round() as i64);
            let distance_to_surface = (y - surface_y).abs();
            let replace = samples
                .get(&key)
                .is_none_or(|(best_distance, _)| distance_to_surface < *best_distance);
            if replace {
                samples.insert(key, (distance_to_surface, t));
            }
        }
        if samples.is_empty() {
            return Err("温度场 CSV 没有可用数据".to_string());
        }
        let mut xs: Vec<f64> = Vec::new();
        let mut zs: Vec<f64> = Vec::new();
        for &(x_key, z_key) in samples.keys() {
            xs.push(x_key as f64 / 1000.0);
            zs.push(z_key as f64 / 1000.0);
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        xs.dedup();
        zs.sort_by(|a, b| a.total_cmp(b));
        zs.dedup();
        let mut values = vec![None; xs.len() * zs.len()];
        for (&(x_key, z_key), &(_, t)) in &samples {
            let x = x_key as f64 / 1000.0;
            let z = z_key as f64 / 1000.0;
            let Ok(xi) = xs.binary_search_by(|value| value.total_cmp(&x)) else {
                continue;
            };
            let Ok(zi) = zs.binary_search_by(|value| value.total_cmp(&z)) else {
                continue;
            };
            values[zi * xs.len() + xi] = Some(t);
        }
        let min_c = values
            .iter()
            .flatten()
            .fold(f64::INFINITY, |min, value| min.min(*value));
        let max_c = values
            .iter()
            .flatten()
            .fold(f64::NEG_INFINITY, |max, value| max.max(*value));
        if !(min_c.is_finite() && max_c.is_finite()) {
            return Err("温度场 CSV 没有有限温度".to_string());
        }
        Ok(Self {
            xs,
            zs,
            values,
            min_c,
            max_c,
            source: path.to_string(),
        })
    }

    pub fn width_mm(&self) -> f64 {
        self.xs
            .last()
            .zip(self.xs.first())
            .map_or(0.0, |(last, first)| last - first)
    }

    pub fn depth_mm(&self) -> f64 {
        self.zs
            .last()
            .zip(self.zs.first())
            .map_or(0.0, |(last, first)| last - first)
    }

    /// Bilinear sample at a point in the field's own XY frame. Outside the field it clamps to the
    /// nearest edge, which keeps a slightly larger STEP board from turning black at its rim.
    pub fn sample(&self, x: f64, z: f64) -> Option<f64> {
        let (nx, nz) = (self.xs.len(), self.zs.len());
        if nx == 0 || nz == 0 || !(x.is_finite() && z.is_finite()) {
            return None;
        }
        let x = x.clamp(
            *self.xs.first().unwrap_or(&0.0),
            *self.xs.last().unwrap_or(&0.0),
        );
        let z = z.clamp(
            *self.zs.first().unwrap_or(&0.0),
            *self.zs.last().unwrap_or(&0.0),
        );
        let xi = bracket(&self.xs, x);
        let zi = bracket(&self.zs, z);
        let (x0, x1, tx) = xi;
        let (z0, z1, tz) = zi;
        let at = |zi: usize, xi: usize| self.values.get(zi * nx + xi).copied().flatten();
        let q00 = at(z0, x0);
        let q10 = at(z0, x1);
        let q01 = at(z1, x0);
        let q11 = at(z1, x1);
        let blend = |a: Option<f64>, b: Option<f64>, t: f64| match (a, b) {
            (Some(a), Some(b)) => Some(a + (b - a) * t),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let low = blend(q00, q10, tx);
        let high = blend(q01, q11, tx);
        blend(low, high, tz)
    }

    pub fn color(&self, value: f64) -> [f32; 3] {
        color_for(value, self.min_c, self.max_c)
    }
}

/// A bracket in a sorted, deduplicated axis: lower index, upper index, upper weight.
fn bracket(axis: &[f64], value: f64) -> (usize, usize, f64) {
    if axis.len() <= 1 {
        return (0, 0, 0.0);
    }
    let upper = axis.partition_point(|item| *item < value);
    let hi = upper.min(axis.len() - 1);
    let lo = hi.saturating_sub(1);
    let span = axis
        .get(hi)
        .zip(axis.get(lo))
        .map_or(1.0, |(hi, lo)| (*hi - *lo).abs().max(1.0e-9));
    let t = ((value - axis[lo]) / span).clamp(0.0, 1.0);
    (lo, hi, t)
}

pub fn color_for(value: f64, min_c: f64, max_c: f64) -> [f32; 3] {
    if !value.is_finite() {
        return [0.48, 0.51, 0.53];
    }
    let span = (max_c - min_c).abs();
    let t = if span <= 1.0e-9 {
        0.5
    } else {
        ((value - min_c) / span).clamp(0.0, 1.0)
    };
    let scaled = (t * (STOPS.len() - 1) as f64) as f32;
    let lower = scaled.floor() as usize;
    let upper = (lower + 1).min(STOPS.len() - 1);
    let mix = scaled - lower as f32;
    let a = STOPS[lower];
    let b = STOPS[upper];
    [
        a[0] + (b[0] - a[0]) * mix,
        a[1] + (b[1] - a[1]) * mix,
        a[2] + (b[2] - a[2]) * mix,
    ]
}

pub fn legend() -> Vec<String> {
    STOPS
        .iter()
        .map(|[r, g, b]| {
            format!(
                "#{:02x}{:02x}{:02x}",
                (r * 255.0).round() as u8,
                (g * 255.0).round() as u8,
                (b * 255.0).round() as u8
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
    use super::*;

    #[test]
    fn picks_the_board_top_not_a_component_layer() {
        let path = std::env::temp_dir().join(format!("tl-scene-field-{}.csv", std::process::id()));
        let text = "x_mm,z_mm,y_mm,t_c\n\
                    0,0,0.1667,30\n\
                    0,0,0.8334,50\n\
                    0,0,1.1667,20\n";
        std::fs::write(&path, text).expect("write field fixture");
        let field =
            SurfaceField::from_csv(&path.to_string_lossy(), 0.9).expect("parse field fixture");
        let _ = std::fs::remove_file(&path);
        assert_eq!(field.max_c, 50.0);
        assert_eq!(field.sample(0.0, 0.0), Some(50.0));
    }
}
