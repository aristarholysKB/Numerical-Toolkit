//! Three-level Richardson extrapolation and fine-grid convergence index.
#![forbid(unsafe_code)]
pub mod mesh;
use anyhow::{ensure, Result};
use serde::Serialize;
#[derive(Clone, Debug, Serialize)]
pub struct Estimate {
    pub refinement_ratio: f64,
    pub observed_order: f64,
    pub extrapolated: f64,
    pub fine_error_estimate: f64,
    pub gci_fine_absolute: f64,
    pub gci_fine_percent: Option<f64>,
}
/// Input pairs (spacing, scalar output), fine to coarse, on geometrically
/// similar grids with a common ratio. The same formula applies to time steps.
pub fn richardson(levels: [[f64; 2]; 3], safety_factor: f64) -> Result<Estimate> {
    ensure!(
        levels.iter().flatten().all(|x| x.is_finite())
            && safety_factor.is_finite()
            && safety_factor >= 1.0,
        "nonfinite data or safety factor below one"
    );
    let [[h1, f1], [h2, f2], [h3, f3]] = levels;
    ensure!(
        0.0 < h1 && h1 < h2 && h2 < h3,
        "expected positive spacings in fine-to-coarse order"
    );
    let r = h2 / h1;
    let r2 = h3 / h2;
    ensure!(
        r.is_finite()
            && r2.is_finite()
            && r > 1.0
            && (r - r2).abs() <= 1e-8 * (r - 1.0).min(r2 - 1.0),
        "requires a common refinement ratio"
    );
    let df = f2 - f1;
    let dc = f3 - f2;
    ensure!(
        df.is_finite() && dc.is_finite() && df != 0.0 && df.signum() == dc.signum(),
        "differences vanish or sequence oscillates"
    );
    let ratio = dc / df;
    ensure!(
        ratio.is_finite() && ratio > 1.0,
        "differences must shrink towards fine grid"
    );
    let p = ratio.ln() / r.ln();
    let correction = df / (ratio - 1.0);
    let ext = f1 - correction;
    let abs = safety_factor * correction.abs();
    ensure!(
        [p, ext, abs].iter().all(|v| v.is_finite()),
        "estimate exceeds numeric range"
    );
    let percent = if f1 == 0.0 {
        None
    } else {
        let v = 100.0 * (abs / f1.abs());
        ensure!(v.is_finite(), "relative GCI exceeds numeric range");
        Some(v)
    };
    Ok(Estimate {
        refinement_ratio: r,
        observed_order: p,
        extrapolated: ext,
        fine_error_estimate: correction.abs(),
        gci_fine_absolute: abs,
        gci_fine_percent: percent,
    })
}

#[derive(Debug, Serialize)]
pub struct Series {
    pub estimates: Vec<Estimate>,
    pub consecutive_orders_consistent: Option<bool>,
}
/// Compare observed orders on overlapping triples. Agreement is an indicator
/// of power-law behavior on these grids, not a proof of asymptotic convergence.
pub fn series(levels: &[[f64; 2]], safety: f64, order_tolerance: f64) -> Result<Series> {
    ensure!(
        levels.len() >= 3 && order_tolerance.is_finite() && order_tolerance >= 0.0,
        "requires at least three levels and a nonnegative order tolerance"
    );
    let estimates = levels
        .windows(3)
        .map(|w| richardson([w[0], w[1], w[2]], safety))
        .collect::<Result<Vec<_>>>()?;
    let consistent = (estimates.len() >= 2).then(|| {
        estimates
            .windows(2)
            .all(|e| (e[1].observed_order - e[0].observed_order).abs() <= order_tolerance)
    });
    Ok(Series {
        estimates,
        consecutive_orders_consistent: consistent,
    })
}
/// Signed secant sensitivity over each successive pair of settings.
pub fn sensitivity(samples: &[[f64; 2]]) -> Result<Vec<f64>> {
    ensure!(
        samples.len() >= 2 && samples.iter().flatten().all(|v| v.is_finite()),
        "need two or more finite settings/results"
    );
    samples
        .windows(2)
        .map(|w| {
            let dx = w[1][0] - w[0][0];
            let slope = (w[1][1] - w[0][1]) / dx;
            ensure!(
                dx.is_finite() && dx > 0.0 && slope.is_finite(),
                "settings must increase and the slope must be finite"
            );
            Ok(slope)
        })
        .collect()
}
