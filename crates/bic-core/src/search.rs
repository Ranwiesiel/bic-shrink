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
    /// The cheapest possible probe `(q_lo, s_lo)` already exceeds the budget, so
    /// no point in the search space can fit. `min_achievable` is that probe's size.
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

/// Probe one candidate, returning its size only when it fits the budget.
/// Keeps every caller's "only accept a fitting point" invariant in one place.
fn fitting_size(
    probe: &mut dyn SizeProbe,
    q: u8,
    scale: f32,
    budget: usize,
) -> Result<Option<usize>, SearchError> {
    let bytes = probe.size(q, scale)?;
    Ok((bytes <= budget).then_some(bytes))
}

/// Maximise `q` (then `scale`) subject to the headroom-adjusted budget, per
/// spec §6.2: feasibility, quality bisection, resolution fallback, headroom
/// recovery and verification.
///
/// `target` is the raw user target; headroom from `budget()` is applied internally — callers must NOT pre-subtract.
pub fn converge(
    probe: &mut dyn SizeProbe,
    target: usize,
    cfg: &SearchCfg,
) -> Result<Outcome, SearchError> {
    // Apply headroom exactly once, here — never at the call site.
    let budget = crate::search::budget(target as u64, cfg);

    // Step 0 — the cheapest possible probe. Step 2 relies on (q_lo, s_lo) fitting.
    let min_achievable = probe.size(cfg.q_lo, cfg.s_lo)?;
    if min_achievable > budget {
        return Err(SearchError::Infeasible { min_achievable });
    }

    // Cache of the last accepted probe; every returned triple is self-consistent
    // and always within the configured floors.
    let (mut q, mut scale, mut bytes) = (cfg.q_lo, cfg.s_lo, min_achievable);

    // Probe q_lo at full scale once. Its size also seeds the analytic scale
    // estimate in the fallback branch.
    let full_bytes = probe.size(cfg.q_lo, 1.0)?;
    if full_bytes <= budget {
        // Step 1 — bisect q ∈ [q_lo, q_max] at s = 1.0, keeping "q always fits".
        scale = 1.0;
        bytes = full_bytes;
        let mut hi = cfg.q_max;
        for _ in 0..8 {
            // Upper mid: when hi - q == 1 this probes hi, so the bracket always
            // closes and a q_max that fits can actually be reached. usize avoids
            // overflowing a u8 at the top of the quality range.
            let mid = (q as usize + hi as usize).div_ceil(2) as u8;
            if let Some(mid_bytes) = fitting_size(probe, mid, 1.0, budget)? {
                q = mid;
                bytes = mid_bytes;
            } else {
                hi = mid;
            }
        }
    } else {
        // Step 2 — resolution search at q = q_lo. size ∝ s², so the analytic
        // estimate lies inside [s_lo, 1]: step 0 proved s_lo fits and the probe
        // above proved 1.0 does not.
        let s0 = ((budget as f64 / full_bytes as f64).sqrt() as f32).clamp(cfg.s_lo, 1.0);
        let mut s_low = cfg.s_lo; // fits (step 0)
        let mut s_high = 1.0f32; // does not fit at q_lo

        // Use the estimate as the first probe and tighten whichever side it falls on.
        if let Some(s0_bytes) = fitting_size(probe, q, s0, budget)? {
            s_low = s0;
            scale = s0;
            bytes = s0_bytes;
        } else {
            s_high = s0;
        }

        // Bisect in log space. The geometric mean of two distinct positive
        // values is strictly between them, so the bracket always shrinks; the
        // guard only stops us if f32 rounds the midpoint onto an endpoint.
        for _ in 0..4 {
            let mid = (s_low as f64 * s_high as f64).sqrt() as f32;
            if mid <= s_low || mid >= s_high {
                break;
            }
            if let Some(mid_bytes) = fitting_size(probe, q, mid, budget)? {
                s_low = mid;
                scale = mid;
                bytes = mid_bytes;
            } else {
                s_high = mid;
            }
        }

        // Step 3 — up to two upward quality nudges at the found scale.
        for bump in [4u8, 2u8] {
            let next = q as usize + bump as usize;
            if next > cfg.q_max as usize {
                continue;
            }
            if let Some(next_bytes) = fitting_size(probe, next as u8, scale, budget)? {
                q = next as u8;
                bytes = next_bytes;
            }
        }
    }

    // Step 4 — headroom recovery, common to both branches: raise q while more
    // than 12 % of the budget is still unused and the ceiling is not reached.
    let headroom_limit = (budget as f64 * 0.12) as usize;
    while budget.saturating_sub(bytes) > headroom_limit && (q as usize) < cfg.q_max as usize {
        let mut raised = false;
        for bump in [4u8, 2u8] {
            let next = q as usize + bump as usize;
            if next > cfg.q_max as usize {
                continue;
            }
            if let Some(next_bytes) = fitting_size(probe, next as u8, scale, budget)? {
                q = next as u8;
                bytes = next_bytes;
                raised = true;
                break;
            }
        }
        if !raised {
            break;
        }
    }

    // Step 5 — verification safety net. Only fitting probes are ever cached, so
    // this is normally a no-op; the configured floors are never crossed.
    if bytes > budget {
        for _ in 0..3 {
            if q == cfg.q_lo {
                break;
            }
            q = ((q as i16 - 3).max(cfg.q_lo as i16)) as u8;
            bytes = probe.size(q, scale)?;
            if bytes <= budget {
                break;
            }
        }
        if bytes > budget {
            scale = (scale * 0.95).max(cfg.s_lo);
            bytes = probe.size(q, scale)?;
        }
    }

    Ok(Outcome { q, scale, bytes })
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

    #[test]
    fn drops_resolution_when_the_quality_floor_does_not_fit() {
        let mut m = Model {
            w: 4000,
            h: 4000,
            k: 1.0,
        };
        // at q=60,s=1: 16e6 * 464 ≈ 7.4e9 — far too big; at s=0.3 it is ≈6.7e8
        let out = converge(&mut m, 800_000_000, &cfg()).unwrap();
        assert!(out.scale < 1.0);
        assert!(out.scale >= 0.30);
        assert_eq!(out.q, 60);
        assert!(m.size(out.q, out.scale).unwrap() <= 784_000_000);
    }

    #[test]
    fn reports_unreachable_rather_than_violating_the_scale_floor() {
        let mut m = Model {
            w: 8000,
            h: 8000,
            k: 1.0,
        };
        // even at (60, 0.30) this is ~2.7e9 bytes
        match converge(&mut m, 50_000_000, &cfg()) {
            Err(SearchError::Infeasible { min_achievable }) => {
                assert_eq!(min_achievable, m.size(60, 0.30).unwrap());
            }
            other => panic!("expected Infeasible, got {other:?}"),
        }
    }

    #[test]
    fn recovers_headroom_by_raising_quality() {
        let mut m = Model {
            w: 1000,
            h: 1000,
            k: 1.0,
        };
        // 1e6 * q^1.5 <= 9.8e8 => q <= ~98, so q_max=88 binds
        let out = converge(&mut m, 1_000_000_000, &cfg()).unwrap();
        assert_eq!(out.q, 88);
    }
}
