
    #[test]
    fn checkpoint_save_load_integrity() {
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
    fn checkpoint_config_mismatch_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("job.ckpt");
        let cfg = FactorJobConfig { seed: 42, ..Default::default() };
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
    fn corrupted_checkpoint_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("bad.ckpt");
        fs::write(&path, b"{not valid json").unwrap();
        let cfg = FactorJobConfig::default();
        assert!(load_job_checkpoint(&path, "91", &cfg).is_err());
    }

    #[test]
    fn resume_equivalence() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("resume.ckpt");
        let n = BigUint::from(143u32);
        let base = FactorJobConfig {
            seed: 7,
            trial_bound: 5,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 100,
            ecm_max_curves: 20,
            operation_budget: 5_000_000,
            ..Default::default()
        };
        let full = factorize(&n, &base).unwrap();

        save_job_checkpoint(&path, "143", &base, &n, &BTreeMap::new(), &[], 0, None).unwrap();

        let mut resumed_cfg = base.clone();
        resumed_cfg.resume_path = Some(path);
        let resumed = factorize(&n, &resumed_cfg).unwrap();

        assert_eq!(full.completeness, resumed.completeness);
        if full.completeness == Completeness::Complete {
            assert_eq!(factors_product(&full), n);
            assert_eq!(factors_product(&resumed), n);
            let mut fa: Vec<_> =
                full.discovered_factors.iter().map(|f| (f.prime.0.clone(), f.exponent)).collect();
            let mut fb: Vec<_> = resumed
                .discovered_factors
                .iter()
                .map(|f| (f.prime.0.clone(), f.exponent))
                .collect();
            fa.sort();
            fb.sort();
            assert_eq!(fa, fb);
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
}
