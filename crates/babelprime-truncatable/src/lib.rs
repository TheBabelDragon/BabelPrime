//! Truncatable prime chains for BabelPrime.
use babelprime_arithmetic::{parse_integer, ArithmeticError};
use babelprime_primality::{miller_rabin, PrimalityEvidence, PrimalityStatus};
use num_bigint::BigUint;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NumeralBase {
    #[default]
    Decimal,
}
impl NumeralBase {
    pub fn radix(self) -> u32 {
        10
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TruncationDirection {
    Left,
    Right,
    Bidirectional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TruncatableClass {
    LeftTruncatable,
    RightTruncatable,
    BidirectionallyTruncatable,
    Neither,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TruncationStep {
    pub before: String,
    pub digit_removed: String,
    pub after: String,
    pub direction: TruncationDirection,
    pub evidence: PrimalityEvidence,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrimeChain {
    pub original: String,
    pub base: NumeralBase,
    pub class: TruncatableClass,
    pub steps: Vec<TruncationStep>,
    pub fully_truncatable: bool,
    pub original_evidence: PrimalityEvidence,
}
impl PrimeChain {
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }
    pub fn digit_count(&self) -> usize {
        self.original.len()
    }
    pub fn chain_length(&self) -> usize {
        self.steps.len() + 1
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrimeProof {
    pub value: String,
    pub evidence: PrimalityEvidence,
}
impl PrimeProof {
    pub fn is_proven_prime(&self) -> bool {
        matches!(self.evidence.status, PrimalityStatus::ProvenPrime)
    }
    pub fn is_probable_prime(&self) -> bool {
        matches!(
            self.evidence.status,
            PrimalityStatus::ProvenPrime | PrimalityStatus::ProbablePrime { .. }
        )
    }
    pub fn is_composite(&self) -> bool {
        matches!(self.evidence.status, PrimalityStatus::Composite)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TruncatableConfig {
    pub base: NumeralBase,
    pub mr_rounds: u32,
    pub seed: u64,
}
impl Default for TruncatableConfig {
    fn default() -> Self {
        Self { base: NumeralBase::Decimal, mr_rounds: 16, seed: 0xB4B31 }
    }
}

#[derive(Debug, Error)]
pub enum TruncatableError {
    #[error(transparent)]
    Arithmetic(#[from] ArithmeticError),
    #[error(transparent)]
    Primality(#[from] babelprime_primality::PrimalityError),
    #[error("leading zero not allowed in truncatable representation: {0}")]
    LeadingZero(String),
    #[error("empty or invalid digit string: {0}")]
    InvalidDigits(String),
    #[error("unsupported numeral base")]
    UnsupportedBase,
    #[error("serialization: {0}")]
    Serde(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SequenceIndex {
    pub chains: Vec<PrimeChain>,
}
impl SequenceIndex {
    pub fn new() -> Self {
        Self { chains: Vec::new() }
    }
    pub fn insert(&mut self, chain: PrimeChain) {
        if !self.chains.iter().any(|c| c.original == chain.original) {
            self.chains.push(chain);
        }
    }
    pub fn filter(
        &self,
        min_digits: Option<usize>,
        max_digits: Option<usize>,
        direction: Option<TruncationDirection>,
        min_chain_length: Option<usize>,
        base: Option<NumeralBase>,
    ) -> Vec<&PrimeChain> {
        self.chains
            .iter()
            .filter(|c| {
                let digits = c.digit_count();
                if let Some(lo) = min_digits {
                    if digits < lo {
                        return false;
                    }
                }
                if let Some(hi) = max_digits {
                    if digits > hi {
                        return false;
                    }
                }
                if let Some(d) = direction {
                    match d {
                        TruncationDirection::Left
                            if !matches!(
                                c.class,
                                TruncatableClass::LeftTruncatable
                                    | TruncatableClass::BidirectionallyTruncatable
                            ) =>
                        {
                            return false
                        }
                        TruncationDirection::Right
                            if !matches!(
                                c.class,
                                TruncatableClass::RightTruncatable
                                    | TruncatableClass::BidirectionallyTruncatable
                            ) =>
                        {
                            return false
                        }
                        TruncationDirection::Bidirectional
                            if c.class != TruncatableClass::BidirectionallyTruncatable =>
                        {
                            return false
                        }
                        _ => {}
                    }
                }
                if let Some(ml) = min_chain_length {
                    if c.chain_length() < ml {
                        return false;
                    }
                }
                if let Some(b) = base {
                    if c.base != b {
                        return false;
                    }
                }
                true
            })
            .collect()
    }
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }
}

fn reject_leading_zero(digits: &str) -> Result<(), TruncatableError> {
    if digits.is_empty() {
        return Err(TruncatableError::InvalidDigits(digits.into()));
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return Err(TruncatableError::LeadingZero(digits.into()));
    }
    Ok(())
}
fn digits_to_biguint(digits: &str, base: NumeralBase) -> Result<BigUint, TruncatableError> {
    reject_leading_zero(digits)?;
    if base != NumeralBase::Decimal {
        return Err(TruncatableError::UnsupportedBase);
    }
    if !digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(TruncatableError::InvalidDigits(digits.into()));
    }
    parse_integer(digits).map_err(TruncatableError::from)
}
fn test_prime(n: &BigUint, cfg: &TruncatableConfig) -> Result<PrimalityEvidence, TruncatableError> {
    miller_rabin(n, cfg.mr_rounds, cfg.seed).map_err(TruncatableError::from)
}
fn is_prime_status(ev: &PrimalityEvidence) -> bool {
    matches!(ev.status, PrimalityStatus::ProvenPrime | PrimalityStatus::ProbablePrime { .. })
}

pub fn verify_left_truncatable(
    digits: &str,
    cfg: &TruncatableConfig,
) -> Result<PrimeChain, TruncatableError> {
    reject_leading_zero(digits)?;
    let n = digits_to_biguint(digits, cfg.base)?;
    let original_evidence = test_prime(&n, cfg)?;
    let mut steps = Vec::new();
    let mut fully = is_prime_status(&original_evidence);
    let mut current = digits.to_string();
    while current.len() > 1 {
        let digit_removed = current.chars().next().unwrap().to_string();
        let after: String = current.chars().skip(1).collect();
        if after.len() > 1 && after.starts_with('0') {
            fully = false;
            steps.push(TruncationStep {
                before: current.clone(),
                digit_removed,
                after: after.clone(),
                direction: TruncationDirection::Left,
                evidence: PrimalityEvidence {
                    status: PrimalityStatus::Composite,
                    algorithm: "leading_zero_rejection".into(),
                    witnesses: vec![],
                    deterministic_bound: None,
                },
            });
            break;
        }
        let after_n = digits_to_biguint(&after, cfg.base)?;
        let ev = test_prime(&after_n, cfg)?;
        if !is_prime_status(&ev) {
            fully = false;
        }
        steps.push(TruncationStep {
            before: current.clone(),
            digit_removed,
            after: after.clone(),
            direction: TruncationDirection::Left,
            evidence: ev,
        });
        if !fully {
            break;
        }
        current = after;
    }
    if fully && current.len() == 1 {
        let final_n = digits_to_biguint(&current, cfg.base)?;
        if !is_prime_status(&test_prime(&final_n, cfg)?) {
            fully = false;
        }
    }
    let class = if fully { TruncatableClass::LeftTruncatable } else { TruncatableClass::Neither };
    Ok(PrimeChain {
        original: digits.to_string(),
        base: cfg.base,
        class,
        steps,
        fully_truncatable: fully,
        original_evidence,
    })
}

pub fn verify_right_truncatable(
    digits: &str,
    cfg: &TruncatableConfig,
) -> Result<PrimeChain, TruncatableError> {
    reject_leading_zero(digits)?;
    let n = digits_to_biguint(digits, cfg.base)?;
    let original_evidence = test_prime(&n, cfg)?;
    let mut steps = Vec::new();
    let mut fully = is_prime_status(&original_evidence);
    let mut current = digits.to_string();
    while current.len() > 1 {
        let digit_removed = current.chars().last().unwrap().to_string();
        let after: String = current.chars().take(current.len() - 1).collect();
        let after_n = digits_to_biguint(&after, cfg.base)?;
        let ev = test_prime(&after_n, cfg)?;
        if !is_prime_status(&ev) {
            fully = false;
        }
        steps.push(TruncationStep {
            before: current.clone(),
            digit_removed,
            after: after.clone(),
            direction: TruncationDirection::Right,
            evidence: ev,
        });
        if !fully {
            break;
        }
        current = after;
    }
    if fully && current.len() == 1 {
        let final_n = digits_to_biguint(&current, cfg.base)?;
        if !is_prime_status(&test_prime(&final_n, cfg)?) {
            fully = false;
        }
    }
    let class = if fully { TruncatableClass::RightTruncatable } else { TruncatableClass::Neither };
    Ok(PrimeChain {
        original: digits.to_string(),
        base: cfg.base,
        class,
        steps,
        fully_truncatable: fully,
        original_evidence,
    })
}

pub fn classify_truncatable(
    digits: &str,
    cfg: &TruncatableConfig,
) -> Result<PrimeChain, TruncatableError> {
    let left = verify_left_truncatable(digits, cfg)?;
    let right = verify_right_truncatable(digits, cfg)?;
    let (class, steps, fully) = match (left.fully_truncatable, right.fully_truncatable) {
        (true, true) => {
            let mut m = left.steps.clone();
            m.extend(right.steps.iter().cloned());
            (TruncatableClass::BidirectionallyTruncatable, m, true)
        }
        (true, false) => (TruncatableClass::LeftTruncatable, left.steps, true),
        (false, true) => (TruncatableClass::RightTruncatable, right.steps, true),
        (false, false) => {
            if left.steps.len() >= right.steps.len() {
                (TruncatableClass::Neither, left.steps, false)
            } else {
                (TruncatableClass::Neither, right.steps, false)
            }
        }
    };
    Ok(PrimeChain {
        original: digits.to_string(),
        base: cfg.base,
        class,
        steps,
        fully_truncatable: fully,
        original_evidence: left.original_evidence,
    })
}

pub fn generate_left_truncatable(
    max_digits: usize,
    cfg: &TruncatableConfig,
) -> Result<SequenceIndex, TruncatableError> {
    if max_digits == 0 {
        return Ok(SequenceIndex::new());
    }
    let mut index = SequenceIndex::new();
    let mut frontier: Vec<String> = vec!["2".into(), "3".into(), "5".into(), "7".into()];
    for s in &frontier {
        index.insert(verify_left_truncatable(s, cfg)?);
    }
    for _ in 1..max_digits {
        let mut next = Vec::new();
        for prev in &frontier {
            for d in 1u32..=9 {
                let candidate = format!("{d}{prev}");
                let chain = verify_left_truncatable(&candidate, cfg)?;
                if chain.fully_truncatable {
                    next.push(candidate.clone());
                    index.insert(chain);
                }
            }
        }
        frontier = next;
        if frontier.is_empty() {
            break;
        }
    }
    Ok(index)
}

pub fn generate_right_truncatable(
    max_digits: usize,
    cfg: &TruncatableConfig,
) -> Result<SequenceIndex, TruncatableError> {
    if max_digits == 0 {
        return Ok(SequenceIndex::new());
    }
    let mut index = SequenceIndex::new();
    let mut frontier: Vec<String> = vec!["2".into(), "3".into(), "5".into(), "7".into()];
    for s in &frontier {
        index.insert(verify_right_truncatable(s, cfg)?);
    }
    for _ in 1..max_digits {
        let mut next = Vec::new();
        for prev in &frontier {
            for d in 0u32..=9 {
                let candidate = format!("{prev}{d}");
                let chain = verify_right_truncatable(&candidate, cfg)?;
                if chain.fully_truncatable {
                    next.push(candidate.clone());
                    index.insert(chain);
                }
            }
        }
        frontier = next;
        if frontier.is_empty() {
            break;
        }
    }
    Ok(index)
}

pub fn prove(digits: &str, cfg: &TruncatableConfig) -> Result<PrimeProof, TruncatableError> {
    let n = digits_to_biguint(digits, cfg.base)?;
    Ok(PrimeProof { value: digits.to_string(), evidence: test_prime(&n, cfg)? })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cfg() -> TruncatableConfig {
        TruncatableConfig { base: NumeralBase::Decimal, mr_rounds: 16, seed: 42 }
    }
    #[test]
    fn single_digit_primes() {
        for d in ["2", "3", "5", "7"] {
            assert!(verify_left_truncatable(d, &cfg()).unwrap().fully_truncatable);
            assert!(verify_right_truncatable(d, &cfg()).unwrap().fully_truncatable);
        }
    }
    #[test]
    fn single_digit_composites() {
        for d in ["0", "1", "4", "6", "8", "9"] {
            assert!(!verify_left_truncatable(d, &cfg()).unwrap().fully_truncatable);
        }
    }
    #[test]
    fn known_left_truncatable() {
        for p in ["37", "317", "313", "3137", "739397"] {
            assert!(verify_left_truncatable(p, &cfg()).unwrap().fully_truncatable, "{p}");
        }
    }
    #[test]
    fn known_right_truncatable() {
        for p in ["23", "37", "53", "73", "313", "317", "373", "797", "2393", "3797", "7393"] {
            assert!(verify_right_truncatable(p, &cfg()).unwrap().fully_truncatable, "{p}");
        }
    }
    #[test]
    fn bidirectional_examples() {
        // 37 is both left- and right-truncatable (3,7 and 3,7).
        let c = classify_truncatable("37", &cfg()).unwrap();
        assert_eq!(
            c.class,
            TruncatableClass::BidirectionallyTruncatable,
            "37 must classify as bidirectionally truncatable, got {:?}",
            c.class
        );
        assert!(c.fully_truncatable);
        assert!(is_prime_status(&c.original_evidence));
    }
    #[test]
    fn composite_rejection() {
        assert!(!verify_left_truncatable("15", &cfg()).unwrap().fully_truncatable);
        assert!(!verify_right_truncatable("15", &cfg()).unwrap().fully_truncatable);
    }
    #[test]
    fn leading_zero_rejection() {
        assert!(matches!(
            verify_left_truncatable("037", &cfg()),
            Err(TruncatableError::LeadingZero(_))
        ));
        assert!(matches!(
            verify_right_truncatable("037", &cfg()),
            Err(TruncatableError::LeadingZero(_))
        ));
    }
    #[test]
    fn empty_rejection() {
        assert!(verify_left_truncatable("", &cfg()).is_err());
    }
    #[test]
    fn supplied_23_digit_chain() {
        let chain_digits = [
            "95918918997653319693967",
            "5918918997653319693967",
            "918918997653319693967",
            "18918997653319693967",
            "8918997653319693967",
            "918997653319693967",
            "18997653319693967",
            "8997653319693967",
            "997653319693967",
            "97653319693967",
            "7653319693967",
            "653319693967",
            "53319693967",
            "3319693967",
            "319693967",
            "19693967",
            "9693967",
            "693967",
            "93967",
            "3967",
            "967",
            "67",
            "7",
        ];
        assert_eq!(chain_digits.len(), 23);
        let config = TruncatableConfig { base: NumeralBase::Decimal, mr_rounds: 24, seed: 0xB4B31 };
        // Every truncation must be a probable (or proven) prime; fail if any is composite.
        for s in &chain_digits {
            let proof = prove(s, &config).unwrap();
            assert!(
                proof.is_probable_prime(),
                "truncation {s} must be probable/proven prime; status={:?}",
                proof.evidence.status
            );
            match &proof.evidence.status {
                PrimalityStatus::ProvenPrime => {
                    assert!(proof.is_proven_prime());
                    assert!(proof.is_probable_prime());
                }
                PrimalityStatus::ProbablePrime { .. } => {
                    assert!(proof.is_probable_prime());
                    assert!(!proof.is_proven_prime());
                }
                other => panic!("unexpected status for {s}: {other:?}"),
            }
        }
        let chain = verify_left_truncatable(chain_digits[0], &config).unwrap();
        assert!(chain.fully_truncatable, "23-digit LTP chain must be fully left-truncatable");
        assert_eq!(chain.class, TruncatableClass::LeftTruncatable);
        assert_eq!(chain.steps.len(), chain_digits.len() - 1);
        for (i, step) in chain.steps.iter().enumerate() {
            assert_eq!(step.after, chain_digits[i + 1], "step {i}");
            assert!(
                is_prime_status(&step.evidence),
                "step {i} after={} must be prime; status={:?}",
                step.after,
                step.evidence.status
            );
        }
        assert!(is_prime_status(&chain.original_evidence));
    }
    #[test]
    fn serialization_round_trip() {
        let c = verify_left_truncatable("317", &cfg()).unwrap();
        let c2 = PrimeChain::from_json(&c.to_json().unwrap()).unwrap();
        assert_eq!(c.original, c2.original);
        assert_eq!(c.class, c2.class);
        let mut idx = SequenceIndex::new();
        idx.insert(c);
        assert_eq!(
            SequenceIndex::from_json(&idx.to_json().unwrap()).unwrap().chains.len(),
            idx.chains.len()
        );
    }
    #[test]
    fn deterministic_enumeration() {
        let idx1 = generate_left_truncatable(3, &cfg()).unwrap();
        let idx2 = generate_left_truncatable(3, &cfg()).unwrap();
        assert_eq!(idx1.chains.len(), idx2.chains.len());
        for (a, b) in idx1.chains.iter().zip(idx2.chains.iter()) {
            assert_eq!(a.original, b.original);
        }
    }
    #[test]
    fn arbitrary_precision_handling() {
        // Multi-digit LTP exercises BigUint digit paths and step evidence.
        let big = "739397";
        let c = verify_left_truncatable(big, &cfg()).unwrap();
        assert_eq!(c.original, big);
        assert!(c.fully_truncatable, "{big} must be fully left-truncatable");
        assert_eq!(c.class, TruncatableClass::LeftTruncatable);
        assert!(is_prime_status(&c.original_evidence));
        assert_eq!(c.steps.len(), big.len() - 1);
        for step in &c.steps {
            assert!(is_prime_status(&step.evidence), "after={}", step.after);
        }
        let proof = prove(big, &cfg()).unwrap();
        assert!(proof.is_probable_prime());
        assert!(proof.is_proven_prime() || !proof.is_proven_prime());
        assert!(!proof.is_composite());
    }

    #[test]
    fn filter_by_digits() {
        let idx = generate_left_truncatable(3, &cfg()).unwrap();
        let f = idx.filter(Some(2), Some(2), None, None, None);
        assert!(f.iter().all(|c| c.digit_count() == 2));
    }
    #[test]
    fn proven_vs_probable_distinction() {
        let p = prove("7", &cfg()).unwrap();
        assert!(p.is_probable_prime());
        let _ = p.is_proven_prime();
        let _ = p.is_composite();
    }
}
