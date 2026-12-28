    #[test]
    fn checkpoint_save_load_integrity() {
        // Baseline (main 84bae373): direct save_job_checkpoint / load_job_checkpoint integrity.
        let dir = tempdir().unwrap();
        let path = dir.path().join("job.ckpt");
        let cfg = FactorJobConfig {
            seed: 42,
            trial_bound: 50,
            enable_rho: true,
            enable_p1: false,
            enable_ecm: false,
            operation_budget: 100_000,
            checkpoint_path: Some(path.clone()),
            checkpoint_interval_ops: 1,
            ..Default::default()
        };
        let n = BigUint::from(91u32);
        let res = factorize(&n, &cfg).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), n);

        let mut factors = BTreeMap::new();
        factors.insert(BigUint::from(7u32), 1u32);
        save_job_checkpoint(
            &path,
            "91",
            &cfg,
            &BigUint::from(13u32),
            &factors,
            &["trial_division".into()],
            123,
            None,
        )
        .unwrap();
        assert!(path.exists());
        let env = load_job_checkpoint(&path, "91", &cfg).unwrap();
        assert_eq!(env.state.remaining, "13");
        assert_eq!(env.operations_consumed, 123);
        assert_eq!(env.state.algorithms_used, vec!["trial_division".to_string()]);
    }

    #[test]
    fn checkpoint_save_load_integrity_e2e_resume() {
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
