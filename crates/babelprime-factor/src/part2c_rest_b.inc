    #[test]
    fn checkpoint_config_mismatch_rejected() {
        // Baseline (main 84bae373): direct checkpoint API — changed seed and changed input.
        let dir = tempdir().unwrap();
        let path = dir.path().join("job.ckpt");
        let cfg = FactorJobConfig {
            seed: 42,
            ..Default::default()
        };
        let mut factors = BTreeMap::new();
        factors.insert(BigUint::from(7u32), 1u32);
        save_job_checkpoint(
            &path,
            "91",
            &cfg,
            &BigUint::from(13u32),
            &factors,
            &["trial_division".into()],
            10,
            None,
        )
        .unwrap();

        let mut bad = cfg.clone();
        bad.seed = 99;
        assert!(load_job_checkpoint(&path, "91", &bad).is_err());
        assert!(load_job_checkpoint(&path, "15", &cfg).is_err());
    }

    #[test]
    fn checkpoint_config_mismatch_rejected_e2e_resume() {
        // Additional end-to-end resume path: seed change rejected via factorize resume.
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
        // Baseline (main 84bae373): direct load_job_checkpoint on corrupt payload.
        let dir = tempdir().unwrap();
        let path = dir.path().join("bad.ckpt");
        fs::write(&path, b"{not valid json").unwrap();
        let cfg = FactorJobConfig::default();
        assert!(load_job_checkpoint(&path, "91", &cfg).is_err());
    }

    #[test]
    fn corrupted_checkpoint_rejected_e2e_resume() {
        // Additional: corrupt resume_path rejected via factorize.
        let dir = tempdir().unwrap();
        let path = dir.path().join("bad.json");
        fs::write(&path, b"{not valid json").unwrap();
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
