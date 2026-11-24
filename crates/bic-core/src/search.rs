/// Bounds and headroom settings that drive the convergence search.
#[derive(Debug, Clone, Copy)]
pub struct SearchCfg {
    pub q_lo: u8,
    pub q_max: u8,
    pub s_lo: f32,
    pub headroom_frac: f32,
    pub headroom_min: usize,
}

/// The only size information the search needs from an encoder.
pub trait SizeProbe {
    fn size(&mut self, q: u8, scale: f32) -> anyhow::Result<usize>;
}

/// A quality/scale pair that fits, together with its measured size.
#[derive(Debug, Clone, Copy)]
pub struct Outcome {
    pub q: u8,
    pub scale: f32,
    pub bytes: usize,
}

#[derive(Debug)]
pub enum SearchError {
    /// No fitting quality exists. Either the cheapest probe `(q_lo, s_lo)` already
    /// exceeds the budget, or `q_lo` fits there but not at full scale (`s = 1.0`)
    /// and the resolution fallback is not yet implemented. `min_achievable` is the
    /// size at `(q_lo, s_lo)` in both cases, so in the second case it actually fits.
    Infeasible { min_achievable: usize },
    /// The probe itself failed (encoder error); kept distinct from infeasibility
    /// so a broken encoder is never reported as "target too small".
    Probe(anyhow::Error),
}

impl From<anyhow::Error> for SearchError {
    fn from(err: anyhow::Error) -> Self {
        SearchError::Probe(err)
    }
}

/// `target − max(2 KiB, 2 % of target)`, with the headroom terms taken from `cfg`.
pub fn budget(target: u64, cfg: &SearchCfg) -> usize {
    let h = ((target as f64 * cfg.headroom_frac as f64) as usize).max(cfg.headroom_min);
    (target as usize).saturating_sub(h)
}

/// Maximise `q` at full scale subject to the headroom-adjusted budget.
///
/// `target` is the raw user target; headroom from `budget()` is applied internally — callers must NOT pre-subtract.
///
/// Steps 2–5 of spec §6.2 (resolution fallback, headroom recovery, verification)
/// belong to the next task; until then a target that cannot fit `q_lo` at
/// `s = 1` is reported as infeasible.
pub fn converge(
    probe: &mut dyn SizeProbe,
    target: usize,
    cfg: &SearchCfg,
) -> Result<Outcome, SearchError> {
    // Apply headroom exactly once, here — never at the call site.
    let budget = crate::search::budget(target as u64, cfg);

    // Feasibility first: the cheapest possible probe.
    let min_achievable = probe.size(cfg.q_lo, cfg.s_lo)?;
    if min_achievable > budget {
        return Err(SearchError::Infeasible { min_achievable });
    }

    // Bisect q at full resolution, keeping the invariant "lo always fits".
    let mut lo = cfg.q_lo;
    let mut lo_bytes = probe.size(lo, 1.0)?;
    if lo_bytes > budget {
        // Task 6 adds the resolution fallback for this case.
        return Err(SearchError::Infeasible { min_achievable });
    }
    let mut hi = cfg.q_max;
    for _ in 0..8 {
        // Upper mid: when hi - lo == 1 this probes hi, so the bracket always
        // closes and a q_max that fits can actually be reached. usize avoids
        // overflowing a u8 at the top of the quality range.
        let mid = ((lo as usize + hi as usize + 1) / 2) as u8;
        let bytes = probe.size(mid, 1.0)?;
        if bytes <= budget {
            lo = mid;
            lo_bytes = bytes;
        } else {
            hi = mid;
        }
    }

    Ok(Outcome {
        q: lo,
        scale: 1.0,
        bytes: lo_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// size = k * w * h * s^2 * q^1.5  — monotone in both arguments.
    struct Model {
        w: u32,
        h: u32,
        k: f64,
    }
    impl SizeProbe for Model {
        fn size(&mut self, q: u8, scale: f32) -> anyhow::Result<usize> {
            let s = scale as f64;
            Ok((self.k * self.w as f64 * self.h as f64 * s * s * (q as f64).powf(1.5)) as usize)
        }
    }
    fn cfg() -> SearchCfg {
        SearchCfg {
            q_lo: 60,
            q_max: 88,
            s_lo: 0.30,
            headroom_frac: 0.02,
            headroom_min: 2048,
        }
    }

    #[test]
    fn budget_subtracts_the_larger_of_two_kib_and_two_percent() {
        assert_eq!(budget(100_000, &cfg()), 97_952);
        assert_eq!(budget(10_000, &cfg()), 7_952);
    }

    #[test]
    fn finds_the_maximal_quality_that_fits_at_full_scale() {
        let mut m = Model {
            w: 2000,
            h: 2000,
            k: 1.0,
        };
        // at s=1: size = 4e6 * q^1.5; q=80 -> ~2.86e9, so target 3e9 leaves q*=81
        let out = converge(&mut m, 3_000_000_000, &cfg()).unwrap();
        assert_eq!(out.scale, 1.0);
        assert!(m.size(out.q, 1.0).unwrap() <= 2_940_000_000);
        assert!(m.size(out.q + 1, 1.0).unwrap() > 2_940_000_000);
    }

    #[test]
    fn reaches_q_max_when_every_quality_fits() {
        // 1e6 * q^1.5 <= 9.8e8 up to q≈98, so q_max=88 must bind.
        let mut m = Model {
            w: 1000,
            h: 1000,
            k: 1.0,
        };
        let out = converge(&mut m, 1_000_000_000, &cfg()).unwrap();
        assert_eq!(out.q, cfg().q_max);
        assert!(out.bytes <= budget(1_000_000_000, &cfg()));
    }

    #[test]
    fn never_returns_quality_below_the_floor() {
        let mut m = Model {
            w: 2000,
            h: 2000,
            k: 1.0,
        };
        let out = converge(&mut m, 2_000_000_000, &cfg()).unwrap();
        assert!(out.q >= 60);
    }

    /// Guards the contract: the caller passes the raw target and `converge`
    /// applies headroom once. Pre-subtracting would silently cost another 2%.
    #[test]
    fn headroom_is_applied_exactly_once() {
        let target = 3_000_000_000u64;
        let c = cfg();
        let cap = budget(target, &c);
        assert!(
            cap < target as usize,
            "the headroom slice must be observable"
        );

        let mut m = Model {
            w: 2000,
            h: 2000,
            k: 1.0,
        };
        let out = converge(&mut m, target as usize, &c).unwrap();
        assert!(out.bytes <= cap);
        assert!(m.size(out.q, out.scale).unwrap() <= cap);

        // A caller that pre-subtracts gets a second headroom slice removed.
        let mut m2 = Model {
            w: 2000,
            h: 2000,
            k: 1.0,
        };
        let pre_subtracted = converge(&mut m2, cap, &c).unwrap();
        assert!(pre_subtracted.q < out.q);
        assert!(pre_subtracted.bytes < out.bytes);
    }
}
