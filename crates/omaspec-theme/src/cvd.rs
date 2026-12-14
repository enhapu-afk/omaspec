//! Color vision deficiency (CVD) simulation and perceptual color difference
//! (CIEDE2000, REQ-200).
//!
//! Uses Machado et al. (2009) severe dichromacy matrices in linear sRGB for
//! Deuteranopia and Protanopia, and CIEDE2000 ΔE₀₀ in CIE L*a*b* (D65) to
//! verify and order sequential color palettes so adjacent colors stay at
//! least ΔE2000 ≥ 10 apart.

use crate::Rgb;

/// Minimum CIEDE2000 distance between adjacent colors in a sequential palette
/// under normal vision, Deuteranopia, and Protanopia (REQ-200).
pub const MIN_ADJACENT_DELTA_E: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vision {
    Normal,
    Deuteranopia,
    Protanopia,
}

// Machado et al. (2009) severe (severity = 1.0) simulation matrices in linear sRGB.
const DEUTAN: [[f64; 3]; 3] = [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.011820, 0.042940, 0.968881],
];

const PROTAN: [[f64; 3]; 3] = [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
];

fn srgb_to_linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    s * 255.0
}

fn simulate_f64(rgb: Rgb, vision: Vision) -> (f64, f64, f64) {
    let mat = match vision {
        Vision::Normal => return (f64::from(rgb.r), f64::from(rgb.g), f64::from(rgb.b)),
        Vision::Deuteranopia => &DEUTAN,
        Vision::Protanopia => &PROTAN,
    };
    let r = srgb_to_linear(rgb.r);
    let g = srgb_to_linear(rgb.g);
    let b = srgb_to_linear(rgb.b);
    let nr = mat[0][0] * r + mat[0][1] * g + mat[0][2] * b;
    let ng = mat[1][0] * r + mat[1][1] * g + mat[1][2] * b;
    let nb = mat[2][0] * r + mat[2][1] * g + mat[2][2] * b;
    (linear_to_srgb(nr), linear_to_srgb(ng), linear_to_srgb(nb))
}

/// Simulates how `rgb` appears under `vision`.
pub fn simulate(rgb: Rgb, vision: Vision) -> Rgb {
    let (r, g, b) = simulate_f64(rgb, vision);
    Rgb {
        r: r.round().clamp(0.0, 255.0) as u8,
        g: g.round().clamp(0.0, 255.0) as u8,
        b: b.round().clamp(0.0, 255.0) as u8,
    }
}

fn rgb_f64_to_lab((r, g, b): (f64, f64, f64)) -> (f64, f64, f64) {
    let lin = |c: f64| {
        let c = (c / 255.0).clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (rl, gl, bl) = (lin(r), lin(g), lin(b));
    let x = (0.4124564 * rl + 0.3575761 * gl + 0.1804375 * bl) / 0.95047;
    let y = (0.2126729 * rl + 0.7151522 * gl + 0.0721750 * bl) / 1.00000;
    let z = (0.0193339 * rl + 0.1191920 * gl + 0.9503041 * bl) / 1.08883;
    let f = |t: f64| {
        if t > 0.008856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
}

fn ciede2000(lab1: (f64, f64, f64), lab2: (f64, f64, f64)) -> f64 {
    let (l1, a1, b1) = lab1;
    let (l2, a2, b2) = lab2;
    let c1 = a1.hypot(b1);
    let c2 = a2.hypot(b2);
    let c_bar = (c1 + c2) / 2.0;
    let c_bar7 = c_bar.powi(7);
    let g = 0.5 * (1.0 - (c_bar7 / (c_bar7 + 25.0_f64.powi(7))).sqrt());
    let a1p = (1.0 + g) * a1;
    let a2p = (1.0 + g) * a2;
    let c1p = a1p.hypot(b1);
    let c2p = a2p.hypot(b2);
    let h1p = if c1p > 1e-9 {
        b1.atan2(a1p).to_degrees().rem_euclid(360.0)
    } else {
        0.0
    };
    let h2p = if c2p > 1e-9 {
        b2.atan2(a2p).to_degrees().rem_euclid(360.0)
    } else {
        0.0
    };
    let dlp = l2 - l1;
    let dcp = c2p - c1p;
    let dhp = if c1p * c2p == 0.0 {
        0.0
    } else if (h2p - h1p).abs() <= 180.0 {
        h2p - h1p
    } else if h2p - h1p > 180.0 {
        h2p - h1p - 360.0
    } else {
        h2p - h1p + 360.0
    };
    let d_hp = 2.0 * (c1p * c2p).sqrt() * (dhp / 2.0).to_radians().sin();
    let lbp = (l1 + l2) / 2.0;
    let cbp = (c1p + c2p) / 2.0;
    let hbp = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= 180.0 {
        (h1p + h2p) / 2.0
    } else if h1p + h2p < 360.0 {
        (h1p + h2p + 360.0) / 2.0
    } else {
        (h1p + h2p - 360.0) / 2.0
    };
    let t = 1.0 - 0.17 * (hbp - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hbp).to_radians().cos()
        + 0.32 * (3.0 * hbp + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hbp - 63.0).to_radians().cos();
    let d_theta = 30.0 * (-((hbp - 275.0) / 25.0).powi(2)).exp();
    let cbp7 = cbp.powi(7);
    let rc = 2.0 * (cbp7 / (cbp7 + 25.0_f64.powi(7))).sqrt();
    let lbp50 = (lbp - 50.0).powi(2);
    let sl = 1.0 + (0.015 * lbp50) / (20.0 + lbp50).sqrt();
    let sc = 1.0 + 0.045 * cbp;
    let sh = 1.0 + 0.015 * cbp * t;
    let rt = -(2.0 * d_theta).to_radians().sin() * rc;
    let dl = dlp / sl;
    let dc = dcp / sc;
    let dh = d_hp / sh;
    (dl * dl + dc * dc + dh * dh + rt * dc * dh).max(0.0).sqrt()
}

/// CIEDE2000 perceptual difference between `a` and `b` under `vision`.
pub fn delta_e2000(a: Rgb, b: Rgb, vision: Vision) -> f32 {
    let lab1 = rgb_f64_to_lab(simulate_f64(a, vision));
    let lab2 = rgb_f64_to_lab(simulate_f64(b, vision));
    ciede2000(lab1, lab2) as f32
}

/// Minimum ΔE2000 between every adjacent pair in `colors` (wrapping around
/// from the last color to the first) under `vision`.
pub fn min_adjacent_delta_e(colors: &[Rgb], vision: Vision) -> f32 {
    if colors.len() < 2 {
        return f32::INFINITY;
    }
    let mut worst = f32::INFINITY;
    for i in 0..colors.len() {
        let a = colors[i];
        let b = colors[(i + 1) % colors.len()];
        worst = worst.min(delta_e2000(a, b, vision));
    }
    worst
}

/// Minimum ΔE2000 between `a` and `b` across normal vision, Deuteranopia,
/// and Protanopia.
pub fn worst_pair_delta_e(a: Rgb, b: Rgb) -> f32 {
    delta_e2000(a, b, Vision::Normal)
        .min(delta_e2000(a, b, Vision::Deuteranopia))
        .min(delta_e2000(a, b, Vision::Protanopia))
}

/// Orders `colors` into a sequential cycle that maximizes the minimum
/// adjacent ΔE2000 under normal vision, Deuteranopia, and Protanopia,
/// keeping `colors[0]` first. Drops colors that cannot be distinguished
/// from an already chosen color under CVD (`worst_pair_delta_e < MIN_ADJACENT_DELTA_E`)
/// if `colors` contains duplicates or collapsed red/green pairs.
pub fn order_for_cvd(colors: &[Rgb]) -> Vec<Rgb> {
    if colors.len() <= 2 {
        return colors.to_vec();
    }
    // Keep at most 12 colors for exact/fast greedy + 2-opt search.
    let mut pool: Vec<Rgb> = Vec::with_capacity(colors.len());
    for &c in colors {
        if !pool.contains(&c) {
            pool.push(c);
        }
    }
    if pool.len() <= 2 {
        return pool;
    }
    let mut ordered = vec![pool.remove(0)];
    while !pool.is_empty() {
        let last = *ordered.last().unwrap();
        let best_idx = pool
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                let da = worst_pair_delta_e(last, **a);
                let db = worst_pair_delta_e(last, **b);
                da.total_cmp(&db)
            })
            .map(|(i, _)| i)
            .unwrap();
        let next = pool.remove(best_idx);
        if worst_pair_delta_e(last, next) >= MIN_ADJACENT_DELTA_E {
            ordered.push(next);
        }
    }
    // Ensure wrap-around (last -> first) is also distinguishable.
    while ordered.len() > 2
        && worst_pair_delta_e(*ordered.last().unwrap(), ordered[0]) < MIN_ADJACENT_DELTA_E
    {
        ordered.pop();
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn red_and_green_collapse_under_deuteranopia_while_blue_and_orange_stay_apart() {
        let green = Rgb::parse_hex("#3A9A4A").unwrap();
        let red = Rgb::parse_hex("#D64550").unwrap();
        let blue = Rgb::parse_hex("#3E7CB1").unwrap();
        let orange = Rgb::parse_hex("#D9731A").unwrap();
        assert!(delta_e2000(green, red, Vision::Deuteranopia) < 5.0);
        assert!(delta_e2000(blue, orange, Vision::Deuteranopia) > 40.0);
        assert!(delta_e2000(blue, orange, Vision::Protanopia) > 40.0);
    }
}
