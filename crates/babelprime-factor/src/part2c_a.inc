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

