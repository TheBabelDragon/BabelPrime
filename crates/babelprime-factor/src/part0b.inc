fn check(
    st: &mut State,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<(), FactorError> {
    if config.operation_budget > 0 && st.ops >= config.operation_budget {
        return Err(FactorError::BudgetExhausted);
    }
    if let Some(dl) = deadline {
        if Instant::now() >= dl {
            return Err(FactorError::Timeout);
        }
    }
    Ok(())
}

fn finalize(
    mut st: State,
    config: &FactorJobConfig,
    start: Instant,
    timed_out: bool,
    budget_hit: bool,
) -> Result<FactorizationResult, FactorError> {
    st.factors = sort_by_prime(st.factors);
    let factors: Vec<FactorPower> = st
        .factors
        .into_iter()
        .map(|(p, e)| {
            let primality = miller_rabin(&p, config.mr_rounds, config.seed)
                .map(|ev| ev.status)
                .unwrap_or(PrimalityStatus::Composite);
            FactorPower {
                prime: CanonicalInteger::from_biguint(&p),
                exponent: e,
                primality,
            }
        })
        .collect();

    let remaining = if st.remaining.is_one() {
        None
    } else {
        Some(CanonicalInteger::from_biguint(&st.remaining))
    };

    let completeness = if remaining.is_none() {
        Completeness::Complete
    } else if factors.is_empty() {
        Completeness::Incomplete
    } else {
        Completeness::Partial
    };

    let verification = if factors.is_empty() && remaining.is_some() {
        VerificationStatus::Partial
    } else {
        VerificationStatus::Verified
    };

    let elapsed = start.elapsed().as_millis() as u64;
    Ok(FactorizationResult {
        schema_version: SCHEMA_VERSION.to_string(),
        algorithm_version: ALGORITHM_VERSION.to_string(),
        input_integer: CanonicalInteger::from_biguint(&st.original),
        discovered_factors: factors,
        primality_status: if completeness == Completeness::Complete {
            PrimalityStatus::Composite
        } else {
            PrimalityStatus::Composite
        },
        verification_status: verification,
        completeness,
        execution_metadata: ExecutionMetadata {
            algorithms_used: st.algorithms,
            input_bit_length: bit_length(&st.original),
            elapsed_ms: elapsed,
            operations_estimate: st.ops,
            budget_exhausted: budget_hit,
            timed_out,
            cancelled: false,
        },
        reproducibility_metadata: ReproducibilityMetadata {
            seed: config.seed,
            config_hash: config.config_hash(),
        },
        remaining_cofactor: remaining,
    })
}

// NOTE: The above finalize is a placeholder reconstruction - we need the ACTUAL file content.
