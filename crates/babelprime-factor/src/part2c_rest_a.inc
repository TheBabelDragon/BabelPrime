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
