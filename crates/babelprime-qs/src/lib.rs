#![allow(clippy::all)]
//! Single-polynomial Quadratic Sieve (correctness-first).
//!
//! Variant: basic QS with one polynomial Q(x)=(⌊√N⌋+x)²−N, logarithmic sieve
//! scoring for candidate selection, exact trial division for smoothness, and
//! GF(2) dependency extraction via `babelprime-linear-algebra`.
//!
//! Not implemented here: large-prime variation, MPQS, SIQS, GNFS.

mod qs_impl;
pub use qs_impl::*;

#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigUint;

    #[test]
    fn legendre_basic() {
        assert_eq!(legendre(&BigUint::from(2u32), 7), 1);
        assert_eq!(legendre(&BigUint::from(3u32), 7), -1);
        assert_eq!(legendre(&BigUint::from(7u32), 7), 0);
    }

    #[test]
    fn tonelli_shanks_cases() {
        let r = tonelli_shanks(&BigUint::from(2u32), 7).unwrap();
        assert_eq!((r * r) % 7, 2);
        let r = tonelli_shanks(&BigUint::from(3u32), 11).unwrap();
        assert_eq!((r * r) % 11, 3);
    }

    #[test]
    fn factor_base_selection() {
        let n = BigUint::from(10403u32);
        let fb = build_factor_base(&n, 50).unwrap();
        assert!(fb.iter().any(|p| p.p == 2));
        for fbp in &fb {
            if fbp.p > 2 {
                let leg = legendre(&n, fbp.p);
                assert!(leg == 1 || leg == 0);
            }
        }
    }

    #[test]
    fn qs_factors_known_semiprime() {
        let n = BigUint::from(10403u32);
        let params = QsParams {
            factor_base_bound: 30,
            sieve_interval: 2000,
            max_relations: 80,
            operation_budget: 2_000_000,
            max_dependencies: 16,
        };
        let out = quadratic_sieve(&n, &params).expect("QS should factor 10403");
        assert!(out.factor > BigUint::one());
        assert!(&out.factor != &n);
        assert_eq!(&n % &out.factor, BigUint::zero());
    }

    #[test]
    fn qs_deterministic() {
        let n = BigUint::from(2041u32);
        let params = QsParams {
            factor_base_bound: 40,
            sieve_interval: 3000,
            max_relations: 100,
            operation_budget: 2_000_000,
            max_dependencies: 16,
        };
        let a = quadratic_sieve(&n, &params).unwrap();
        let b = quadratic_sieve(&n, &params).unwrap();
        assert_eq!(a.factor, b.factor);
        assert_eq!(a.operations, b.operations);
    }

    #[test]
    fn invalid_config() {
        let p = QsParams {
            factor_base_bound: 1,
            ..Default::default()
        };
        assert!(p.validate().is_err());
    }

    #[test]
    fn budget_exhaustion() {
        let n = BigUint::from(10403u32);
        let params = QsParams {
            factor_base_bound: 20,
            sieve_interval: 5000,
            max_relations: 200,
            operation_budget: 5,
            max_dependencies: 4,
        };
        let err = quadratic_sieve(&n, &params).unwrap_err();
        assert!(matches!(
            err,
            QsError::BudgetExhausted | QsError::NoFactor | QsError::InvalidConfig(_)
        ));
    }
}
