#![allow(
    clippy::needless_range_loop,
    clippy::manual_div_ceil,
    clippy::collapsible_if,
    clippy::single_match,
    clippy::manual_is_multiple_of,
    clippy::needless_question_mark
)]
//! Basic single-polynomial Quadratic Sieve implementation.
use babelprime_arithmetic::gcd;
use babelprime_linear_algebra::{BitRow, Gf2Matrix};
use num_bigint::{BigInt, BigUint, Sign};
use num_traits::{One, Signed, Zero};
use std::collections::BTreeSet;
use thiserror::Error;

pub const QS_ALGORITHM_ID: &str = "quadratic_sieve";
pub const QS_ALGORITHM_VERSION: &str = "0.1.0";
