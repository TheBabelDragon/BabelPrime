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
        // Baseline: prime 97 (exact factor count and exponent).
        let res = factorize(&97u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(res.discovered_factors.len(), 1);
        assert_eq!(res.discovered_factors[0].exponent, 1);
        assert_eq!(factors_product(&res), BigUint::from(97u32));
    }

    #[test]
    fn factor_prime_small() {
        // Additional coverage for a smaller prime input.
        let res = factorize(&17u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(res.discovered_factors.len(), 1);
        assert_eq!(res.discovered_factors[0].exponent, 1);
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
        // Baseline: 12 = 2^2 * 3
        let res = factorize(&12u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(12u32));
        let two = res
            .discovered_factors
            .iter()
            .find(|f| f.prime.0 == "2")
            .expect("2");
        assert_eq!(two.exponent, 2);
    }

    #[test]
    fn factor_repeated_powers_360() {
        // Extended multi-prime power coverage: 360 = 2^3 * 3^2 * 5
        let res = factorize(&360u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(360u32));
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
        // Baseline: multi-algorithm path with fixed seed on 455839.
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
        assert_eq!(
            a.reproducibility_metadata.config_hash,
            b.reproducibility_metadata.config_hash
        );
        assert_eq!(factors_product(&a), n);
        assert_eq!(a.reproducibility_metadata.seed, 0xDEADBEEF);
    }

    #[test]
    fn deterministic_seeded_runs_semiprime() {
        // Additional small-semiprime reproducibility check.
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
        let a = FactorJobConfig::default();
        let b = FactorJobConfig::default();
        assert_eq!(a.config_hash(), b.config_hash());
        assert_eq!(a.config_hash().len(), 64);
        let c = FactorJobConfig {
            seed: 99,
            ..Default::default()
        };
        assert_ne!(a.config_hash(), c.config_hash());
    }

include!("part2c_rest_a.inc");
include!("part2c_rest_a_tail.inc");
include!("part2c_rest_b.inc");
}
