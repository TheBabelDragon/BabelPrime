//! Deterministic strategy recommendations over existing factorization capabilities.

use crate::types::{StrategyDecision, StrategyProfile};
use babelprime_factor::FactorJobConfig;
use num_bigint::BigUint;
use num_traits::Zero;

/// Recommend config for an input under a named profile.
/// QS remains opt-in; never auto-enabled. GNFS/quantum are never selected.
pub fn recommend(
    input: &BigUint,
    profile: StrategyProfile,
    base: Option<&FactorJobConfig>,
) -> (FactorJobConfig, StrategyDecision) {
    let bits = if input.is_zero() { 0 } else { input.bits() };
    let mut cfg = base.cloned().unwrap_or_else(FactorJobConfig::default);
    let qs = cfg.enable_qs;

    let reason = match profile {
        StrategyProfile::Baseline => {
            if base.is_none() {
                cfg = FactorJobConfig::default();
            }
            format!(
                "baseline profile; input_bits={bits}; existing tested FactorJobConfig defaults"
            )
        }
        StrategyProfile::Conservative => {
            cfg.trial_bound = cfg.trial_bound.max(50_000);
            cfg.enable_rho = true;
            cfg.enable_p1 = true;
            cfg.enable_ecm = true;
            cfg.ecm_b1 = cfg.ecm_b1.clamp(500, 1_000);
            cfg.ecm_max_curves = cfg.ecm_max_curves.clamp(5, 10);
            cfg.enable_qs = false;
            cfg.operation_budget = cfg.operation_budget.max(5_000_000);
            cfg.timeout_ms = cfg.timeout_ms.max(15_000);
            format!("conservative profile; input_bits={bits}; limited ECM; QS disabled")
        }
        StrategyProfile::Balanced => {
            cfg.trial_bound = cfg.trial_bound.max(100_000);
            cfg.enable_rho = true;
            cfg.enable_p1 = true;
            cfg.enable_ecm = true;
            if bits > 40 {
                cfg.ecm_b1 = cfg.ecm_b1.max(2_000);
                cfg.ecm_max_curves = cfg.ecm_max_curves.max(20);
            }
            cfg.enable_qs = qs;
            cfg.operation_budget = cfg.operation_budget.max(10_000_000);
            cfg.timeout_ms = cfg.timeout_ms.max(30_000);
            format!(
                "balanced profile; input_bits={bits}; QS opt-in={}",
                cfg.enable_qs
            )
        }
        StrategyProfile::Research => {
            cfg.trial_bound = cfg.trial_bound.max(200_000);
            cfg.enable_rho = true;
            cfg.enable_p1 = true;
            cfg.enable_ecm = true;
            cfg.ecm_b1 = cfg.ecm_b1.max(5_000);
            if cfg.ecm_b2 == 0 {
                cfg.ecm_b2 = cfg.ecm_b1.saturating_mul(10);
            }
            cfg.ecm_max_curves = cfg.ecm_max_curves.max(40);
            cfg.enable_qs = qs;
            cfg.operation_budget = cfg.operation_budget.max(50_000_000);
            cfg.timeout_ms = cfg.timeout_ms.max(120_000);
            format!(
                "research profile; input_bits={bits}; aggressive ECM; QS opt-in only (enabled={})",
                cfg.enable_qs
            )
        }
    };

    let decision = StrategyDecision {
        profile,
        reason,
        config_hash: cfg.config_hash(),
        enable_qs: cfg.enable_qs,
    };
    (cfg, decision)
}

/// Scale only runtime limits for retry. Algorithmic config / config_hash unchanged.
pub fn scale_runtime_limits(cfg: &mut FactorJobConfig, budget_mult: f64, timeout_mult: f64) {
    let b = (cfg.operation_budget as f64 * budget_mult).ceil() as u64;
    let t = (cfg.timeout_ms as f64 * timeout_mult).ceil() as u64;
    cfg.operation_budget = b.max(cfg.operation_budget);
    cfg.timeout_ms = t.max(cfg.timeout_ms);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_disables_qs_by_default() {
        let n = BigUint::from(143u32);
        let (cfg, d) = recommend(&n, StrategyProfile::Baseline, None);
        assert!(!cfg.enable_qs);
        assert_eq!(d.profile, StrategyProfile::Baseline);
    }

    #[test]
    fn research_does_not_auto_enable_qs() {
        let n = BigUint::from(1_048_583u64);
        let (cfg, _) = recommend(&n, StrategyProfile::Research, None);
        assert!(!cfg.enable_qs);
    }

    #[test]
    fn scale_limits_preserves_config_hash() {
        let mut cfg = FactorJobConfig::default();
        let h0 = cfg.config_hash();
        scale_runtime_limits(&mut cfg, 2.0, 2.0);
        assert_eq!(cfg.config_hash(), h0);
        assert!(cfg.operation_budget >= 20_000_000);
    }
}
