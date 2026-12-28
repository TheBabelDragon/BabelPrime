//! Basic single-polynomial Quadratic Sieve (correctness-first).
mod sieve;
pub use sieve::*;

#[cfg(test)]
mod tests {
    use super::*;
    use babelprime_linear_algebra::{BitRow, Gf2Matrix};
    use num_bigint::{BigInt, BigUint};
    use num_traits::One;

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
        let fb = build_factor_base(&BigUint::from(10403u32), 50).unwrap();
        assert!(fb.iter().any(|p| p.p == 2));
        for fbp in &fb {
            if fbp.p > 2 {
                let leg = legendre(&BigUint::from(10403u32), fbp.p);
                assert!(leg == 1 || leg == 0, "p={}", fbp.p);
            }
        }
    }

    #[test]
    fn qs_factors_known_semiprime() {
        let n = BigUint::from(10403u32);
        let p = QsParams {
            factor_base_bound: 30,
            sieve_interval: 2000,
            max_relations: 80,
            operation_budget: 2_000_000,
            max_dependencies: 16,
        };
        let out = quadratic_sieve(&n, &p).expect("QS");
        assert!(out.factor > BigUint::one());
        assert!(out.factor != n);
        assert_eq!(&n % &out.factor, BigUint::from(0u32));
        let other = &n / &out.factor;
        assert_eq!(&out.factor * &other, n);
    }

    #[test]
    fn qs_deterministic() {
        let n = BigUint::from(2041u32);
        let p = QsParams {
            factor_base_bound: 40,
            sieve_interval: 3000,
            max_relations: 100,
            operation_budget: 2_000_000,
            max_dependencies: 16,
        };
        let a = quadratic_sieve(&n, &p).unwrap();
        let b = quadratic_sieve(&n, &p).unwrap();
        assert_eq!(a.factor, b.factor);
        assert_eq!(a.operations, b.operations);
    }

    #[test]
    fn invalid_config() {
        assert!(QsParams { factor_base_bound: 1, ..Default::default() }.validate().is_err());
        assert!(QsParams { operation_budget: 0, ..Default::default() }.validate().is_err());
        assert!(QsParams { sieve_interval: 0, ..Default::default() }.validate().is_err());
        assert!(QsParams { max_relations: 0, ..Default::default() }.validate().is_err());
        // max_dependencies == 0 is valid: collect-only / no dependency search.
        assert!(QsParams { max_dependencies: 0, ..Default::default() }.validate().is_ok());
    }

    #[test]
    fn budget_exhaustion() {
        let n = BigUint::from(10403u32);
        let p = QsParams {
            factor_base_bound: 200,
            sieve_interval: 50_000,
            max_relations: 500,
            operation_budget: 50,
            max_dependencies: 32,
        };
        let err = quadratic_sieve(&n, &p).unwrap_err();
        assert!(
            matches!(err, QsError::BudgetExhausted(_)),
            "must surface BudgetExhausted under a deterministic finite budget, got {err:?}"
        );
        assert!(err.operations() > 0);
    }

    #[test]
    fn timeout_propagates() {
        use std::time::{Duration, Instant};
        let n = BigUint::from(10403u32);
        let p = QsParams {
            factor_base_bound: 80,
            sieve_interval: 10_000,
            max_relations: 200,
            operation_budget: 5_000_000,
            max_dependencies: 32,
        };
        let deadline = Some(Instant::now() - Duration::from_millis(1));
        let err = quadratic_sieve_with_deadline(&n, &p, deadline).unwrap_err();
        assert!(matches!(err, QsError::Timeout(_)), "must surface Timeout, got {err:?}");
    }

    #[test]
    fn input_too_small() {
        let err = quadratic_sieve(&BigUint::from(1u32), &QsParams::default()).unwrap_err();
        assert_eq!(err, QsError::InputTooSmall);
    }

    #[test]
    fn gf2_dependency_verifies_against_rows() {
        let mut m = Gf2Matrix::new(4).unwrap();
        let mut r0 = BitRow::zeros(4).unwrap();
        r0.set(0);
        r0.set(1);
        r0.set(3);
        m.push_row(r0.clone()).unwrap();
        m.push_row(r0).unwrap();
        let deps = m.find_dependencies(4).unwrap();
        assert!(!deps.is_empty());
        for d in &deps {
            let mut acc = BitRow::zeros(4).unwrap();
            for &i in d {
                acc.xor_with(m.row(i).unwrap());
            }
            assert!(acc.is_zero());
        }
    }

    #[test]
    fn rank_deficient_multiple_deps() {
        let mut m = Gf2Matrix::new(3).unwrap();
        let mut r = BitRow::zeros(3).unwrap();
        r.set(0);
        r.set(2);
        for _ in 0..3 {
            m.push_row(r.clone()).unwrap();
        }
        let deps = m.find_dependencies(8).unwrap();
        assert!(deps.len() >= 2);
        for d in &deps {
            let mut acc = BitRow::zeros(3).unwrap();
            for &i in d {
                acc.xor_with(m.row(i).unwrap());
            }
            assert!(acc.is_zero());
        }
    }

    #[test]
    fn negative_relation_sign_column() {
        let q_neg = BigInt::from(-12);
        let fb = vec![
            FactorBasePrime { p: 2, root1: 0, root2: 0, log_score: 1.0 },
            FactorBasePrime { p: 3, root1: 0, root2: 0, log_score: 1.0 },
        ];
        let mut ops = 0u64;
        let exp = exact_smooth(&q_neg, &fb, &mut ops, 1000)
            .unwrap()
            .expect("12 should be smooth over {2,3}");
        assert_eq!(exp[0], 1, "negative Q must set sign column");
        assert_eq!(exp[1], 0);
        assert_eq!(exp[2], 1);
    }
}
