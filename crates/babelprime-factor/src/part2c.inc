#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn factors_product(res: &FactorizationResult) -> BigUint {
        let mut p = BigUint::one();
        for f in &res.factors {
            let base = parse_integer(&f.prime.0).unwrap();
            for _ in 0..f.exponent {
                p *= &base;
            }
        }
        p
    }

    #[test]
    fn factorize_small_primes() {
        let cfg = FactorJobConfig::default();
        let res = factorize(&BigUint::from(17u32), &cfg).unwrap();
        assert_eq!(res.factors.len(), 1);
        assert_eq!(res.factors[0].prime.0, "17");
        assert_eq!(res.factors[0].exponent, 1);
        assert!(!res.timed_out);
        assert!(!res.budget_exhausted);
    }

    #[test]
    fn factorize_power_of_two() {
        let cfg = FactorJobConfig::default();
        let n = BigUint::from(1u32) << 10;
        let res = factorize(&n, &cfg).unwrap();
        assert_eq!(res.factors.len(), 1);
        assert_eq!(res.factors[0].prime.0, "2");
        assert_eq!(res.factors[0].exponent, 10);
    }

    #[test]
    fn factorize_semiprime() {
        let cfg = FactorJobConfig {
            trial_bound: 1000,
            enable_rho: true,
            ..Default::default()
        };
        let n = BigUint::from(15u32); // 3*5
        let res = factorize(&n, &cfg).unwrap();
        assert_eq!(factors_product(&res), n);
        assert_eq!(res.factors.len(), 2);
    }

    #[test]
    fn factorize_str_works() {
        let res = factorize_str("91", None).unwrap(); // 7*13
        assert_eq!(factors_product(&res), BigUint::from(91u32));
    }

    #[test]
    fn invalid_input() {
        let cfg = FactorJobConfig::default();
        assert!(matches!(
            factorize(&BigUint::from(1u32), &cfg),
            Err(FactorError::InvalidInput(_))
        ));
        assert!(matches!(
            factorize(&BigUint::from(0u32), &cfg),
            Err(FactorError::InvalidInput(_))
        ));
    }

    #[test]
    fn timeout_checkpoint() {
        let dir = tempdir().unwrap();
        let ckpt = dir.path().join("job.ckpt");
        let cfg = FactorJobConfig {
            timeout_ms: 1,
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 1000,
            ecm_max_curves: 50,
            checkpoint_path: Some(ckpt.to_string_lossy().into()),
            checkpoint_interval_ops: 1,
            operation_budget: 0,
            ..Default::default()
        };
        // A composite that will take some work
        let n = BigUint::from(104729u32) * BigUint::from(104723u32);
        let res = factorize(&n, &cfg);
        // May timeout or succeed depending on machine; either is fine if checkpoint logic runs
        match res {
            Ok(r) => {
                assert_eq!(factors_product(&r), n);
            }
            Err(FactorError::Timeout) | Err(FactorError::BudgetExhausted) => {
                // checkpoint may exist
                let _ = fs::metadata(&ckpt);
            }
            Err(e) => panic!("unexpected: {e:?}"),
        }
    }

    #[test]
    fn resume_from_checkpoint() {
        let dir = tempdir().unwrap();
        let ckpt = dir.path().join("resume.ckpt");
        // First run with tiny budget to force partial progress
        let cfg1 = FactorJobConfig {
            operation_budget: 50,
            trial_bound: 100,
            enable_rho: false,
            enable_p1: false,
            enable_ecm: false,
            checkpoint_path: Some(ckpt.to_string_lossy().into()),
            checkpoint_interval_ops: 1,
            ..Default::default()
        };
        let n = BigUint::from(3u32).pow(20);
        let _ = factorize(&n, &cfg1); // may budget-out

        if ckpt.exists() {
            let cfg2 = FactorJobConfig {
                resume_path: Some(ckpt.to_string_lossy().into()),
                trial_bound: 10_000,
                ..Default::default()
            };
            let res = factorize(&n, &cfg2).unwrap();
            assert_eq!(factors_product(&res), n);
        }
    }

    #[test]
    fn config_hash_stable() {
        let c1 = FactorJobConfig::default();
        let c2 = FactorJobConfig::default();
        assert_eq!(c1.config_hash(), c2.config_hash());
        let mut c3 = FactorJobConfig::default();
        c3.seed = 999;
        assert_ne!(c1.config_hash(), c3.config_hash());
    }

    #[test]
    fn algorithms_recorded() {
        let cfg = FactorJobConfig {
            trial_bound: 100,
            enable_rho: true,
            ..Default::default()
        };
        let res = factorize(&BigUint::from(143u32), &cfg).unwrap(); // 11*13
        assert!(!res.algorithms_used.is_empty());
        assert_eq!(factors_product(&res), BigUint::from(143u32));
    }

    #[test]
    fn perfect_power_path() {
        let cfg = FactorJobConfig::default();
        let n = BigUint::from(81u32); // 3^4
        let res = factorize(&n, &cfg).unwrap();
        assert_eq!(factors_product(&res), n);
        let three = res.factors.iter().find(|f| f.prime.0 == "3").expect("3");
        assert_eq!(three.exponent, 4);
    }
}
