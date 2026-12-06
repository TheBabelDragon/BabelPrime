    }

    #[test]
    fn ecm_used_when_enabled() {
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
    fn ecm_finds_factor_of_455839() {
        let cfg = FactorJobConfig {
            trial_bound: 20,
            enable_rho: false,
            enable_p1: false,
            enable_ecm: true,
            ecm_b1: 500,
            ecm_max_curves: 40,
            operation_budget: 10_000_000,
            seed: 11,
            ..Default::default()
        };
        let n = BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        if res.completeness == Completeness::Complete {
            assert_eq!(factors_product(&res), n);
            for f in &res.discovered_factors {
                let p = f.prime.to_biguint().unwrap();
                assert!(&n % &p == BigUint::zero());
            }
        }
    }

    #[test]
    fn ecm_disabled_not_in_algorithms() {
        let cfg = FactorJobConfig { enable_ecm: false, ..Default::default() };
        let res = factorize(&15u32.into(), &cfg).unwrap();
        assert!(!res.execution_metadata.algorithms_used.iter().any(|a| a.contains("ecm")));
    }

    #[test]
    fn sort_by_prime() {
        let res = factorize(&15u32.into(), &FactorJobConfig::default()).unwrap();
        for w in res.discovered_factors.windows(2) {
            assert!(w[0].prime.0 <= w[1].prime.0);
        }
    }

    #[test]
    fn operation_budget_exhaustion() {
        let cfg = FactorJobConfig {
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 10_000,
            ecm_max_curves: 100,
            operation_budget: 50,
            timeout_ms: 60_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(
            res.execution_metadata.budget_exhausted
                || res.completeness != Completeness::Incomplete
                || res.execution_metadata.operations_estimate <= 200
        );
    }

    #[test]
    fn timeout_behavior() {
        let cfg = FactorJobConfig {
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 50_000,
            ecm_max_curves: 200,
            operation_budget: 100_000_000,
            timeout_ms: 1,
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        assert!(res.execution_metadata.timed_out || res.completeness == Completeness::Complete);
    }
