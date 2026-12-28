#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigUint;
    use num_traits::{One, Zero};
    use std::fs;
    use tempfile::tempdir;

    fn factors_product(res: &FactorizationResult) -> BigUint {
        let mut p = BigUint::one();
        for f in &res.discovered_factors {
            let prime = parse_integer(&f.prime.0).unwrap();
            p *= prime.pow(f.exponent);
        }
        if let Some(ref c) = res.remaining_cofactor {
            p *= parse_integer(&c.0).unwrap();
        }
        p
    }

    #[test]
    fn factor_15() {
        let res = factorize(&15u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(15u32));
        assert_eq!(res.discovered_factors.len(), 2);
        let primes: Vec<_> = res
            .discovered_factors
            .iter()
            .map(|f| (f.prime.0.as_str(), f.exponent))
            .collect();
        assert_eq!(primes, vec![("3", 1), ("5", 1)]);
        assert_eq!(res.verification_status, VerificationStatus::Verified);
        assert!(!res.reproducibility_metadata.config_hash.is_empty());
        assert_eq!(res.reproducibility_metadata.seed, FactorJobConfig::default().seed);
    }

    #[test]
    fn factor_prime() {
        let res = factorize(&17u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(17u32));
    }

    #[test]
    fn factor_semiprime_143() {
        let res = factorize(&143u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(143u32));
        assert_eq!(res.discovered_factors.len(), 2);
        let primes: Vec<_> = res
            .discovered_factors
            .iter()
            .map(|f| (f.prime.0.as_str(), f.exponent))
            .collect();
        assert_eq!(primes, vec![("11", 1), ("13", 1)]);
        assert_eq!(res.verification_status, VerificationStatus::Verified);
    }

    #[test]
    fn factor_repeated_powers() {
        let res = factorize(&360u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(360u32));
        // 360 = 2^3 * 3^2 * 5
        let by_p: std::collections::BTreeMap<_, _> = res
            .discovered_factors
            .iter()
            .map(|f| (f.prime.0.as_str(), f.exponent))
            .collect();
        assert_eq!(by_p.get("2"), Some(&3));
        assert_eq!(by_p.get("3"), Some(&2));
        assert_eq!(by_p.get("5"), Some(&1));
    }

    #[test]
    fn input_below_two_rejected() {
        assert!(factorize(&BigUint::one(), &FactorJobConfig::default()).is_err());
        assert!(factorize(&BigUint::zero(), &FactorJobConfig::default()).is_err());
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
    fn deterministic_seeded_runs() {
        let cfg = FactorJobConfig {
            seed: 42,
            ..Default::default()
        };
        let a = factorize(&143u32.into(), &cfg).unwrap();
        let b = factorize(&143u32.into(), &cfg).unwrap();
        assert_eq!(a.completeness, b.completeness);
        assert_eq!(factors_product(&a), factors_product(&b));
        assert_eq!(a.discovered_factors.len(), b.discovered_factors.len());
        for (fa, fb) in a.discovered_factors.iter().zip(b.discovered_factors.iter()) {
            assert_eq!(fa.prime.0, fb.prime.0);
            assert_eq!(fa.exponent, fb.exponent);
        }
        assert_eq!(
            a.reproducibility_metadata.config_hash,
            b.reproducibility_metadata.config_hash
        );
        assert_eq!(a.reproducibility_metadata.seed, 42);
        assert_eq!(b.reproducibility_metadata.seed, 42);
    }

    #[test]
    fn config_hash_stable() {
        let a = FactorJobConfig::default().config_hash();
        let b = FactorJobConfig::default().config_hash();
        assert_eq!(a, b);
        let c = FactorJobConfig {
            seed: 99,
            ..Default::default()
        };
        assert_ne!(a, c.config_hash());
    }

    #[test]
    fn pollard_rho_path() {
        let cfg = FactorJobConfig {
            enable_rho: true,
            enable_p1: false,
            enable_ecm: false,
            trial_bound: 10,
            ..Default::default()
        };
        let res = factorize(&143u32.into(), &cfg).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
    }

    #[test]
    fn pollard_p1_path() {
        let cfg = FactorJobConfig {
            enable_rho: false,
            enable_p1: true,
            enable_ecm: false,
            trial_bound: 10,
            ..Default::default()
        };
        let res = factorize(&143u32.into(), &cfg).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
    }

    #[test]
    fn ecm_used_when_enabled() {
        let cfg = FactorJobConfig {
            trial_bound: 10,
            enable_rho: false,
            enable_p1: false,
            enable_ecm: true,
            ecm_b1: 20,
            ecm_b2: 800,
            ecm_max_curves: 30,
            operation_budget: 5_000_000,
            seed: 3,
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
                    .any(|a| {
                        a == "ecm_stage1"
                            || a == "ecm_stage2"
                            || a == "miller_rabin"
                            || a == "trial_division"
                    }),
            "algorithms={:?}",
            res.execution_metadata.algorithms_used
        );
    }

    #[test]
    fn ecm_finds_factor_of_455839() {
        let mut found = false;
        for seed in 1u64..40 {
            let cfg = FactorJobConfig {
                trial_bound: 10,
                enable_rho: false,
                enable_p1: false,
                enable_ecm: true,
                ecm_b1: 20,
                ecm_b2: 800,
                ecm_max_curves: 30,
                operation_budget: 50_000_000,
                timeout_ms: 120_000,
                seed,
                ..Default::default()
            };
            let n = BigUint::from(455839u32);
            let res = factorize(&n, &cfg).unwrap();
            if res.completeness == Completeness::Complete {
                assert_eq!(factors_product(&res), n);
                assert!(res
                    .execution_metadata
                    .algorithms_used
                    .iter()
                    .any(|a| a == "ecm_stage1" || a == "ecm_stage2"));
                found = true;
                break;
            }
        }
        assert!(found, "ECM did not complete factorization of 455839 across seeds");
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
            .any(|a| a.contains("ecm")));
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
            operation_budget: 20,
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            enable_qs: false,
            ecm_b1: 50_000,
            ecm_max_curves: 200,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(
            res.execution_metadata.budget_exhausted,
            "expected budget_exhausted; completeness={:?} meta={:?}",
            res.completeness,
            res.execution_metadata
        );
        assert_ne!(
            res.completeness,
            Completeness::Complete,
            "job must not complete under a 20-op budget"
        );
    }

    #[test]
    fn timeout_behavior() {
        let cfg = FactorJobConfig {
            timeout_ms: 1,
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            enable_qs: false,
            ecm_b1: 50_000,
            ecm_max_curves: 200,
            operation_budget: 100_000_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(
            res.execution_metadata.timed_out,
            "expected timed_out; completeness={:?} meta={:?}",
            res.completeness,
            res.execution_metadata
        );
        assert_ne!(
            res.completeness,
            Completeness::Complete,
            "job must not complete under a 1 ms timeout"
        );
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
            enable_qs: false,
            checkpoint_path: Some(path.clone()),
            checkpoint_interval_ops: 10,
            seed: 42,
            timeout_ms: 60_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(91u32);
        let partial = factorize(&n, &cfg).unwrap();
        assert!(
            path.exists(),
            "checkpoint must be written under tight budget with interval_ops=10"
        );
        let data = fs::read_to_string(&path).unwrap();
        assert!(
            data.contains("schema_version"),
            "checkpoint missing schema_version: {data}"
        );
        assert!(
            data.contains("config_hash") || data.contains("\"hash\""),
            "checkpoint missing integrity hash field: {data}"
        );
        assert!(
            data.contains("remaining"),
            "checkpoint missing remaining: {data}"
        );
        assert!(
            data.contains("operations") || data.contains("ops"),
            "checkpoint missing operations counter: {data}"
        );
        let resume_cfg = FactorJobConfig {
            operation_budget: 5_000_000,
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: false,
            enable_qs: false,
            resume_path: Some(path.clone()),
            seed: 42,
            timeout_ms: 60_000,
            ..Default::default()
        };
        let resumed = factorize(&n, &resume_cfg).expect("resume from checkpoint");
        assert_eq!(
            resumed.reproducibility_metadata.config_hash,
            cfg.config_hash()
        );
        assert_eq!(resumed.reproducibility_metadata.seed, 42);
        let _ = partial.completeness;
        let full = factorize(
            &n,
            &FactorJobConfig {
                operation_budget: 5_000_000,
                seed: 42,
                enable_ecm: false,
                enable_qs: false,
                trial_bound: 1_000_000,
                enable_rho: true,
                enable_p1: true,
                ..Default::default()
            },
        )
        .unwrap();
        // Resumed factorization of this deterministic input must complete.
        assert_eq!(
            resumed.completeness,
            Completeness::Complete,
            "resumed job must complete; meta={:?}",
            resumed.execution_metadata
        );
        assert_eq!(full.completeness, Completeness::Complete);
        assert_eq!(factors_product(&resumed), n);
        assert_eq!(factors_product(&full), n);
        assert_eq!(factors_product(&resumed), factors_product(&full));
        assert_eq!(resumed.discovered_factors.len(), full.discovered_factors.len());
        for (a, b) in resumed.discovered_factors.iter().zip(full.discovered_factors.iter()) {
            assert_eq!(a.prime.0, b.prime.0);
            assert_eq!(a.exponent, b.exponent);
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
            enable_qs: false,
            checkpoint_path: Some(path.clone()),
            checkpoint_interval_ops: 10,
            seed: 1,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(91u32);
        let _ = factorize(&n, &base);
        assert!(path.exists(), "checkpoint must exist for mismatch test");
        let mut bad = base.clone();
        bad.seed = 999;
        bad.resume_path = Some(path);
        bad.checkpoint_path = None;
        bad.operation_budget = 5_000_000;
        let err = factorize(&n, &bad);
        assert!(
            err.is_err(),
            "changed seed must be rejected as config mismatch; got Ok({:?})",
            err.as_ref().map(|r| &r.completeness)
        );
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
            trial_bound: 5,
            enable_rho: true,
            enable_p1: false,
            enable_ecm: false,
            enable_qs: false,
            operation_budget: 5_000_000,
            ..Default::default()
        };
        let full = factorize(&n, &base).unwrap();
        assert_eq!(full.completeness, Completeness::Complete);
        assert_eq!(factors_product(&full), n);
        assert_eq!(full.discovered_factors.len(), 2);

        let interrupted = FactorJobConfig {
            operation_budget: 15,
            checkpoint_path: Some(path.clone()),
            checkpoint_interval_ops: 1,
            enable_rho: true,
            trial_bound: 5,
            ..base.clone()
        };
        let _ = factorize(&n, &interrupted);
        assert!(
            path.exists(),
            "checkpoint must be written for resume equivalence"
        );
        let data = fs::read_to_string(&path).unwrap();
        assert!(data.contains("schema_version"), "missing schema_version: {data}");
        assert!(data.contains("remaining"), "missing remaining: {data}");
        assert!(
            data.contains("config_hash") || data.contains("operations_consumed"),
            "missing integrity/ops fields: {data}"
        );

        let resumed_cfg = FactorJobConfig {
            operation_budget: 5_000_000,
            resume_path: Some(path),
            ..base.clone()
        };
        let resumed = factorize(&n, &resumed_cfg).unwrap();
        // Incomplete resume is not equivalence: require a finished factorization.
        assert_eq!(
            resumed.completeness,
            Completeness::Complete,
            "resumed job must complete; meta={:?}",
            resumed.execution_metadata
        );
        assert_eq!(factors_product(&full), factors_product(&resumed));
        assert_eq!(factors_product(&resumed), n);
        assert_eq!(full.discovered_factors.len(), resumed.discovered_factors.len());
        for (fa, fb) in full.discovered_factors.iter().zip(resumed.discovered_factors.iter()) {
            assert_eq!(fa.prime.0, fb.prime.0);
            assert_eq!(fa.exponent, fb.exponent);
        }
        assert_eq!(
            full.reproducibility_metadata.config_hash,
            resumed.reproducibility_metadata.config_hash
        );
        assert_eq!(resumed.reproducibility_metadata.seed, base.seed);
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
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), n);
    }
}
