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
        let res = factorize(&17u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(res.discovered_factors.len(), 1);
        assert_eq!(res.discovered_factors[0].prime.0, "17");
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
