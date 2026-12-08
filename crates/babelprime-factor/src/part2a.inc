#[allow(clippy::too_many_arguments)]
pub fn save_job_checkpoint(
    path: &std::path::Path,
    input: &str,
    config: &FactorJobConfig,
    remaining: &BigUint,
    factors: &BTreeMap<BigUint, u32>,
    algorithms_used: &[String],
    ops: u64,
    ecm: Option<EcmCheckpointState>,
) -> Result<(), FactorError> {
    let state = FactorJobCheckpointState {
        remaining: remaining.to_str_radix(10),
        factors: factors.iter().map(|(p, e)| (p.to_str_radix(10), *e)).collect(),
        algorithms_used: algorithms_used.to_vec(),
        ecm,
    };
    let mut env = CheckpointEnvelope::new(
        ALGORITHM_VERSION,
        input,
        &config.config_hash(),
        config.seed,
        ops,
        "factor_job",
        state,
    )
    .map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    if config.checkpoint_auth == AuthMode::Authenticated {
        if let Some(key) = config.resolve_auth_key()? {
            env = env
                .with_authentication(&key)
                .map_err(|e| FactorError::InvalidInput(e.to_string()))?;
        }
    }
    save_checkpoint(path, &env).map_err(|e| FactorError::InvalidInput(e.to_string()))
}

fn load_job_checkpoint(
    path: &std::path::Path,
    input: &str,
    config: &FactorJobConfig,
) -> Result<CheckpointEnvelope<FactorJobCheckpointState>, FactorError> {
    let key = config.resolve_auth_key()?;
    let env: CheckpointEnvelope<FactorJobCheckpointState> =
        load_checkpoint_with_auth(path, config.checkpoint_auth, key.as_ref())
            .map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    env.validate_for_job(
        input,
        &config.config_hash(),
        config.seed,
        "factor_job",
        ALGORITHM_VERSION,
    )
    .map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    // Authenticated mode already enforced by load_checkpoint_with_auth.
    Ok(env)
}

fn finalize(
    st: State,
    config: &FactorJobConfig,
    start: Instant,
    timed_out: bool,
    budget_hit: bool,
) -> Result<FactorizationResult, FactorError> {
    let mut discovered: Vec<FactorPower> = st
        .factors
        .into_iter()
        .map(|(p, e)| {
            let status = miller_rabin(&p, config.mr_rounds, config.seed)
                .map(|ev| ev.status)
                .unwrap_or(PrimalityStatus::Composite);
            FactorPower {
                prime: CanonicalInteger::from_biguint(&p),
                exponent: e,
                primality: status,
            }
        })
        .collect();
    discovered.sort_by(|a, b| a.prime.0.cmp(&b.prime.0));

    let remaining_cofactor = if st.remaining > BigUint::one() {
        Some(CanonicalInteger::from_biguint(&st.remaining))
    } else {
        None
    };

    let completeness = if st.remaining.is_one() {
        Completeness::Complete
    } else if !discovered.is_empty() {
        Completeness::Partial
    } else {
        Completeness::Incomplete
    };

    let input_primality = if completeness == Completeness::Complete
        && discovered.len() == 1
        && discovered[0].exponent == 1
    {
        discovered[0].primality.clone()
    } else if completeness == Completeness::Complete {
        PrimalityStatus::Composite
    } else {
        PrimalityStatus::Undetermined
    };

    Ok(FactorizationResult {
        schema_version: SCHEMA_VERSION.into(),
        algorithm_version: ALGORITHM_VERSION.into(),
        input_integer: CanonicalInteger::from_biguint(&st.original),
        discovered_factors: discovered,
        primality_status: input_primality,
        verification_status: VerificationStatus::Verified,
        completeness,
        execution_metadata: ExecutionMetadata {
            algorithms_used: st.algorithms,
            input_bit_length: bit_length(&st.original),
            elapsed_ms: start.elapsed().as_millis() as u64,
            operations_estimate: st.ops,
            budget_exhausted: budget_hit,
            timed_out,
            cancelled: false,
        },
        reproducibility_metadata: ReproducibilityMetadata {
            seed: config.seed,
            config_hash: config.config_hash(),
        },
        remaining_cofactor,
    })
}

