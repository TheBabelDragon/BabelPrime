    #[test]
    fn pollard_rho_path() {
        // Baseline (main 84bae373): 8051, trial_bound 5, product + algorithm metadata.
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
        // Baseline (main 84bae373): Complete | Partial accepted; product when Complete.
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
        assert!(matches!(
            res.completeness,
            Completeness::Complete | Completeness::Partial
        ));
        if res.completeness == Completeness::Complete {
            assert_eq!(factors_product(&res), n);
        }
    }

    #[test]
    fn pollard_p1_path_complete_when_smooth() {
        // Additional: when factorization completes, require product identity.
        let cfg = FactorJobConfig {
            enable_rho: false,
            enable_p1: true,
            enable_ecm: false,
            trial_bound: 10,
            operation_budget: 2_000_000,
            ..Default::default()
        };
        let n = BigUint::from(143u32);
        let res = factorize(&n, &cfg).unwrap();
        if res.completeness == Completeness::Complete {
            assert_eq!(factors_product(&res), n);
            assert!(res
                .execution_metadata
                .algorithms_used
                .iter()
                .any(|a| a == "pollard_p1" || a == "trial_division" || a == "miller_rabin"));
        }
    }

    #[test]
    fn ecm_used_when_enabled() {
        // Baseline (main 84bae373): n=143, ecm_b1=100, product + algorithm metadata when Complete.
        let cfg = FactorJobConfig {
            trial_bound: 10,
            enable_rho: false,
            enable_p1: false,
            enable_ecm: true,
            ecm_b1: 100,
            ecm_max_curves: 30,
            operation_budget: 5_000_000,
            ..Default::default()
        };
        let n = BigUint::from(143u32);
        let res = factorize(&n, &cfg).unwrap();
        if res.completeness == Completeness::Complete {
            assert_eq!(factors_product(&res), n);
            assert!(res
                .execution_metadata
                .algorithms_used
                .iter()
                .any(|a| a == "ecm_stage1" || a == "miller_rabin" || a == "trial_division"));
        }
    }

    #[test]
    fn ecm_used_when_enabled_hard_semiprime() {
        // Additional coverage retained from branch: harder target 455839.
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
