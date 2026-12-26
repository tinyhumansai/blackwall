//! A second opinion on prices.

/// The integral of the rate from docs/ram.md, by Gauss-Legendre quadrature: it shares
/// nothing with the program's power series.
///
/// - `supply`: where to start, in base units of RAM.
/// - `ram`: how far to go.
/// - `target`: the supply the curve aims for.
///
/// Returns TINY in base units.
pub(super) fn integral_price(supply: u64, ram: u64, target: u64) -> f64 {
    const NODES: [(f64, f64); 5] = [
        (0.0, 0.568_888_888_888_888_9),
        (0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
        (-0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
        (0.906_179_845_938_664, 0.236_926_885_056_189_1),
        (-0.906_179_845_938_664, 0.236_926_885_056_189_1),
    ];
    const PANELS: u32 = 64;
    let half = ram as f64 / f64::from(PANELS) / 2.0;
    let mut sum = 0.0;
    for panel in 0..PANELS {
        let middle = supply as f64 + half * f64::from(2 * panel + 1);
        for (node, weight) in NODES {
            let x = (middle + half * node) / target as f64;
            sum += weight * 1e6 * (2.0 * x.powi(3)).exp();
        }
    }
    sum * half
}
