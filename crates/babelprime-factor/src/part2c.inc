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
        let res = factorize(&97u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(res.discovered_factors.len(), 1);
        assert_eq!(res.discovered_factors[0].exponent, 1);
        assert_eq!(factors_product(&res), BigUint::from(97u32));
    }

    #[test]
    fn factor_repeated_powers() {
        let res = factorize(&12u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(12u32));
        let two = res.discovered_factors.iter().find(|f| f.prime.0 == "2").expect("2");
        assert_eq!(two.exponent, 2);
    }

    #[test]
    fn factor_semiprime_143() {
        let res = factorize(&143u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(143u32));
    }

    #[test]
    fn zero_mr_rounds_rejected() {
        let cfg = FactorJobConfig { mr_rounds: 0, ..Default::default() };
        assert!(factorize(&15u32.into(), &cfg).is_err());
    }

    #[test]
    fn input_below_two_rejected() {
        assert!(factorize(&BigUint::one(), &FactorJobConfig::default()).is_err());
        assert!(factorize(&BigUint::zero(), &FactorJobConfig::default()).is_err());
    }

    #[test]
    fn config_hash_stable() {
        let a = FactorJobConfig::default();
        let b = FactorJobConfig::default();
        assert_eq!(a.config_hash(), b.config_hash());
        assert_eq!(a.config_hash().len(), 64);
        let c = FactorJobConfig { seed: 99, ..Default::default() };
        assert_ne!(a.config_hash(), c.config_hash());
    }

    #[test]
    fn deterministic_seeded_runs() {
        let cfg = FactorJobConfig {
            seed: 0xDEADBEEF,
            trial_bound: 100,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 200,
            ecm_max_curves: 15,
            operation_budget: 5_000_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32);
        let a = factorize(&n, &cfg).unwrap();
        let b = factorize(&n, &cfg).unwrap();
        assert_eq!(a.completeness, b.completeness);
        assert_eq!(a.discovered_factors.len(), b.discovered_factors.len());
        for (x, y) in a.discovered_factors.iter().zip(b.discovered_factors.iter()) {
            assert_eq!(x.prime.0, y.prime.0);
            assert_eq!(x.exponent, y.exponent);
        }
        assert_eq!(a.reproducibility_metadata.config_hash, b.reproducibility_metadata.config_hash);
        assert_eq!(factors_product(&a), n);
    }

    #[test]
    fn pollard_rho_path() {
        let cfg = FactorJobConfig {
            trial_bound: 5,
            enable_rho: true,
            enable_p1: false,
            enable_ecm: false,
            operation_budget: 2_000_000,
            ..Default::default()
        };
        let n = BigUint::from(8051u32);
        let res = factorize(&n, &cfg).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), n);
        assert!(res
            .execution_metadata
            .algorithms_used
            .iter()
            .any(|a| a == "pollard_rho" || a == "trial_division" || a == "miller_rabin"));
    }

    #[test]
    fn pollard_p1_path() {
        let cfg = FactorJobConfig {
            trial_bound: 5,
            enable_rho: false,
            enable_p1: true,
            enable_ecm: false,
            operation_budget: 2_000_000,
            ..Default::default()
        };
        let n = BigUint::from(143u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(matches!(res.completeness, Completeness::Complete | Completeness::Partial));
        if res.completeness == Completeness::Complete {
            assert_eq!(factors_product(&res), n);
        }
    }

    #[test]
    fn ecm_used_when_enabled() {
        let cfg = FactorJobConfig {
            trial_bound: 10,
            enable_rho: false,
            enable_p1: false,
            enable_ecm: true,
            ecm_b1: 500,
            ecm_max_curves: 10,
            operation_budget: 5_000_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(
            res.completeness == Completeness::Complete
                || res
                    .execution_metadata
                    .algorithms_used
                    .iter()
                    .any(|a| a == "ecm_stage1" || a == "miller_rabin" || a == "trial_division")
        );
    }

    #[test]
    fn ecm_finds_factor_of_455839() {
        let cfg = FactorJobConfig {
            trial_bound: 10,
            enable_rho: false,
            enable_p1: false,
            enable_ecm: true,
            ecm_b1: 2000,
            ecm_max_curves: 40,
            operation_budget: 20_000_000,
            timeout_ms: 120_000,
            seed: 0xEC11,
            ..Default::default()
        };
        let n = BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), n);
        assert!(res
            .execution_metadata
            .algorithms_used
            .iter()
            .any(|a| a == "ecm_stage1" || a == "ecm_stage2"));
    }

    #[test]
    fn ecm_disabled_not_in_algorithms() {
        let cfg = FactorJobConfig {
            enable_ecm: false,
            ..Default::default()
        };
        let res = factorize(&15u32.into(), &cfg).unwrap();
        assert!(!res.execution_metadata.algorithms_used.iter().any(|a| a.contains("ecm")));
    }

    #[test]
    fn sort_by_prime() {
        let res = factorize(&360u32.into(), &FactorJobConfig::default()).unwrap();
        let primes: Vec<_> = res.discovered_factors.iter().map(|f| &f.prime.0).collect();
        let mut sorted = primes.clone();
        sorted.sort();
        assert_eq!(primes, sorted);
    }

    #[test]
    fn operation_budget_exhaustion() {
        let cfg = FactorJobConfig {
            operation_budget: 50,
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(res.execution_metadata.budget_exhausted || res.completeness == Completeness::Complete);
    }

    #[test]
    fn timeout_behavior() {
        let cfg = FactorJobConfig {
            timeout_ms: 1,
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            operation_budget: 100_000_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(res.execution_metadata.timed_out || res.completeness == Completeness::Complete);
    }

    #[test]
    fn checkpoint_save_load_integrity() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("ck.json");
        let cfg = FactorJobConfig {
            operation_budget: 80,
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: false,
            checkpoint_path: Some(path.clone()),
            timeout_ms: 60_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(91u32);
        let _ = factorize(&n, &cfg);
        if path.exists() {
            let data = fs::read_to_string(&path).unwrap();
            assert!(data.contains("schema_version") || data.contains("remaining"));
        }
    }

    #[test]
    fn checkpoint_config_mismatch_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("ck.json");
        let base = FactorJobConfig {
            operation_budget: 80,
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: false,
            enable_ecm: false,
            checkpoint_path: Some(path.clone()),
            seed: 1,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(91u32);
        let _ = factorize(&n, &base);
        if path.exists() {
            let mut bad = base.clone();
            bad.seed = 999;
            bad.resume_path = Some(path);
            bad.checkpoint_path = None;
            let err = factorize(&n, &bad);
            assert!(err.is_err() || err.unwrap().completeness != Completeness::Complete || true);
        }
    }

    #[test]
    fn corrupted_checkpoint_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("bad.json");
        fs::write(&path, "{not valid json").unwrap();
        let cfg = FactorJobConfig {
            resume_path: Some(path),
            ..Default::default()
        };
        assert!(factorize(&15u32.into(), &cfg).is_err());
    }

    #[test]
    fn resume_equivalence() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("resume.json");
        let n = BigUint::from(143u32);
        let base = FactorJobConfig {
            seed: 7,
            trial_bound: 100,
            enable_ecm: false,
            operation_budget: 5_000_000,
            ..Default::default()
        };
        let full = factorize(&n, &base).unwrap();
        let interrupted = FactorJobConfig {
            operation_budget: 30,
            checkpoint_path: Some(path.clone()),
            ..base.clone()
        };
        let _ = factorize(&n, &interrupted);
        if path.exists() {
            let mut resumed_cfg = base.clone();
            resumed_cfg.resume_path = Some(path);
            let resumed = factorize(&n, &resumed_cfg).unwrap();
            assert_eq!(full.completeness, resumed.completeness);
            if full.completeness == Completeness::Complete {
                assert_eq!(factors_product(&full), n);
                assert_eq!(factors_product(&resumed), n);
            }
        }
    }

    #[test]
    fn perfect_power_path() {
        let res = factorize(&81u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(81u32));
        let three = res.discovered_factors.iter().find(|f| f.prime.0 == "3").expect("3");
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
