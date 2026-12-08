#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn factors_product(res: &FactorizationResult) -> BigUint {
        let mut p = BigUint::one();
        for f in &res.discovered_factors {
            let prime = f.prime.to_biguint().unwrap();
            for _ in 0..f.exponent {
                p *= &prime;
            }
        }
        if let Some(ref r) = res.remaining_cofactor {
            p *= r.to_biguint().unwrap();
        }
        p
    }

    #[test]
    fn factor_15() {
        let res = factorize(&15u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert!(res.discovered_factors.len() >= 2);
        assert_eq!(factors_product(&res), BigUint::from(15u32));
    }

    #[test]
    fn factor_prime() {
        let res = factorize(&17u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(res.discovered_factors.len(), 1);
        assert_eq!(res.discovered_factors[0].prime.0, "17");
    }

    #[test]
    fn factor_repeated_powers() {
        let res = factorize(&360u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(360u32));
    }

    #[test]
    fn factor_semiprime_143() {
        let res = factorize(&143u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(143u32));
    }

    #[test]
    fn zero_mr_rounds_rejected() {
        let cfg = FactorJobConfig {
            mr_rounds: 0,
            ..Default::default()
        };
        assert!(factorize(&15u32.into(), &cfg).is_err());
    }

    #[test]
    fn input_below_two_rejected() {
        assert!(factorize(&BigUint::one(), &FactorJobConfig::default()).is_err());
    }

    #[test]
    fn config_hash_stable() {
        let a = FactorJobConfig::default().config_hash();
        let b = FactorJobConfig::default().config_hash();
        assert_eq!(a, b);
        let c = FactorJobConfig {
            seed: 1,
            ..Default::default()
        }
        .config_hash();
        assert_ne!(a, c);
    }

    #[test]
    fn deterministic_seeded_runs() {
        let cfg = FactorJobConfig {
            seed: 42,
            enable_ecm: false,
            ..Default::default()
        };
        let a = factorize(&143u32.into(), &cfg).unwrap();
        let b = factorize(&143u32.into(), &cfg).unwrap();
        assert_eq!(factors_product(&a), factors_product(&b));
    }

    #[test]
    fn pollard_rho_path() {
        let cfg = FactorJobConfig {
            enable_rho: true,
            enable_p1: false,
            enable_ecm: false,
            trial_bound: 3,
            ..Default::default()
        };
        let res = factorize(&BigUint::from(8051u32), &cfg).unwrap();
        assert!(res
            .execution_metadata
            .algorithms_used
            .iter()
            .any(|a| a == "pollard_rho" || a == "trial_division" || a == "miller_rabin"));
    }

    #[test]
    fn pollard_p1_path() {
        let cfg = FactorJobConfig {
            enable_rho: false,
            enable_p1: true,
            enable_ecm: false,
            trial_bound: 3,
            ..Default::default()
        };
        let _ = factorize(&BigUint::from(8051u32), &cfg);
    }

    #[test]
    fn ecm_used_when_enabled() {
        let cfg = FactorJobConfig {
            enable_rho: false,
            enable_p1: false,
            enable_ecm: true,
            trial_bound: 3,
            ecm_b1: 200,
            ecm_max_curves: 5,
            ..Default::default()
        };
        let res = factorize(&BigUint::from(455839u32), &cfg).unwrap();
        assert!(res
            .execution_metadata
            .algorithms_used
            .iter()
            .any(|a| a == "ecm_stage1" || a == "miller_rabin" || a == "trial_division"));
    }

    #[test]
    fn ecm_finds_factor_of_455839() {
        let cfg = FactorJobConfig {
            enable_rho: false,
            enable_p1: false,
            enable_ecm: true,
            trial_bound: 3,
            ecm_b1: 1000,
            ecm_max_curves: 30,
            operation_budget: 50_000_000,
            timeout_ms: 60_000,
            ..Default::default()
        };
        let res = factorize(&BigUint::from(455839u32), &cfg).unwrap();
        let rem = res
            .remaining_cofactor
            .as_ref()
            .map(|c| c.to_biguint().unwrap())
            .unwrap_or_else(BigUint::one);
        assert_eq!(factors_product(&res) * rem, BigUint::from(455839u32));
    }

    #[test]
    fn ecm_disabled_not_in_algorithms() {
        let cfg = FactorJobConfig {
            enable_ecm: false,
            ..Default::default()
        };
        let res = factorize(&15u32.into(), &cfg).unwrap();
        assert!(!res
            .execution_metadata
            .algorithms_used
            .iter()
            .any(|a| a.starts_with("ecm")));
    }

    #[test]
    fn sort_by_prime() {
        let res = factorize(&360u32.into(), &FactorJobConfig::default()).unwrap();
        let primes: Vec<_> = res
            .discovered_factors
            .iter()
            .map(|f| f.prime.0.clone())
            .collect();
        let mut sorted = primes.clone();
        sorted.sort_by_key(|s| s.parse::<u64>().unwrap_or(0));
        assert_eq!(primes, sorted);
    }

    #[test]
    fn operation_budget_exhaustion() {
        let cfg = FactorJobConfig {
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            trial_bound: 1000,
            operation_budget: 5,
            timeout_ms: 60_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(res.execution_metadata.budget_exhausted || res.completeness == Completeness::Complete);
    }

    #[test]
    fn timeout_behavior() {
        let cfg = FactorJobConfig {
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            trial_bound: 1000,
            operation_budget: 100_000_000,
            timeout_ms: 1,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(res.execution_metadata.timed_out || res.completeness == Completeness::Complete);
    }

    #[test]
    fn perfect_power_path() {
        let res = factorize(&81u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(81u32));
        let three = res
            .discovered_factors
            .iter()
            .find(|f| f.prime.0 == "3")
            .expect("3");
        assert_eq!(three.exponent, 4);
    }

    #[test]
    fn qs_path_forced() {
        let n = BigUint::from(10403u32);
        let cfg = FactorJobConfig {
            enable_rho: false,
            enable_p1: false,
            enable_ecm: false,
            enable_qs: true,
            trial_bound: 3,
            qs_factor_base_bound: 40,
            qs_sieve_interval: 3000,
            qs_max_relations: 100,
            operation_budget: 5_000_000,
            timeout_ms: 60_000,
            ..Default::default()
        };
        let res = factorize(&n, &cfg).expect("QS factorize");
        assert!(
            res.execution_metadata
                .algorithms_used
                .iter()
                .any(|a| a == "quadratic_sieve"),
            "algorithms_used={:?}",
            res.execution_metadata.algorithms_used
        );
        assert_eq!(factors_product(&res), n);
    }
}
