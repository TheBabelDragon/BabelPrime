fn trial(
    n: &BigUint,
    bound: u64,
    ops: &mut u64,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<Option<BigUint>, FactorError> {
    let mut d = BigUint::from(3u32);
    let limit = BigUint::from(bound);
    let upper = n.sqrt() + BigUint::one();
    let upper = if limit < upper { limit } else { upper };
    while d <= upper {
        if config.operation_budget > 0 && *ops >= config.operation_budget {
            return Err(FactorError::BudgetExhausted);
        }
        if let Some(dl) = deadline {
            if Instant::now() >= dl {
                return Err(FactorError::Timeout);
            }
        }
        *ops += 1;
        if n % &d == BigUint::zero() {
            return Ok(Some(d));
        }
        d += 2u32;
    }
    Ok(None)
}

fn rho(
    n: &BigUint,
    seed: u64,
    ops: &mut u64,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<Option<BigUint>, FactorError> {
    if !n.bit(0) {
        return Ok(Some(2u32.into()));
    }
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    for _attempt in 0u64..4 {
        let c = BigUint::from(rng.gen_range(1u64..1000));
        let mut x = BigUint::from(rng.gen_range(2u64..10_000));
        let mut y = x.clone();
        let mut d = BigUint::one();
        let f = |x: &BigUint| (x * x + &c) % n;
        let max = (config.operation_budget / 10).clamp(1_000, 100_000);
        let mut steps = 0u64;
        while d.is_one() && steps < max {
            if config.operation_budget > 0 && *ops >= config.operation_budget {
                return Err(FactorError::BudgetExhausted);
            }
            if let Some(dl) = deadline {
                if Instant::now() >= dl {
                    return Err(FactorError::Timeout);
                }
            }
            x = f(&x);
            y = f(&f(&y));
            let diff = if x > y { &x - &y } else { &y - &x };
            d = gcd(&diff, n);
            *ops += 3;
            steps += 1;
        }
        if !d.is_one() && &d != n {
            return Ok(Some(d));
        }
    }
    Ok(None)
}

fn p1(
    n: &BigUint,
    seed: u64,
    ops: &mut u64,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<Option<BigUint>, FactorError> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ 0x5041);
    let a0 = if n > &BigUint::from(4u32) {
        let range = n - BigUint::from(3u32);
        let mut bytes = vec![0u8; (range.bits() as usize / 8) + 2];
        rng.fill_bytes(&mut bytes);
        BigUint::from_bytes_be(&bytes) % &range + BigUint::from(2u32)
    } else {
        BigUint::from(2u32)
    };
    let mut a = a0 % n;
    if a.is_zero() || a.is_one() {
        a = BigUint::from(2u32);
    }
    let bound = config.trial_bound.clamp(1000, 50_000);
    for i in 2..=bound {
        if config.operation_budget > 0 && *ops >= config.operation_budget {
            return Err(FactorError::BudgetExhausted);
        }
        if let Some(dl) = deadline {
            if Instant::now() >= dl {
                return Err(FactorError::Timeout);
            }
        }
        a = mod_pow(&a, &BigUint::from(i), n)?;
        if a.is_zero() {
            continue;
        }
        let am1 = &a - BigUint::one();
        let g = gcd(&am1, n);
        *ops += 5;
        if g > BigUint::one() && &g < n {
            return Ok(Some(g));
        }
    }
    Ok(None)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FactorJobCheckpointState {
    pub remaining: String,
    pub factors: Vec<(String, u32)>,
    pub algorithms_used: Vec<String>,
    pub ecm: Option<EcmCheckpointState>,
}

fn run_ecm(
    st: &mut State,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
    resume_ecm: Option<EcmCheckpointState>,
) -> Result<Option<(BigUint, EcmStage)>, FactorError> {
    let b2 = if config.ecm_b2 > 0 {
        Some(config.ecm_b2)
    } else {
        None
    };
    let mut params = EcmParams::stage1_only(
        config.ecm_b1,
        config.ecm_max_curves,
        config.seed ^ 0xEC11,
    );
    params.b2 = b2;
    let absolute_budget = config.operation_budget;
    let timeout = deadline.map(|d| d.saturating_duration_since(Instant::now()));
    let input = st.remaining.to_str_radix(10);
    let auth_key = config.resolve_auth_key()?;
    let ckpt_cfg = config.checkpoint_path.as_ref().map(|p| {
        let mut c = CheckpointConfig {
            path: p.clone(),
            interval_ops: if config.checkpoint_interval_ops == 0 {
                50_000
            } else {
                config.checkpoint_interval_ops
            },
            auth_mode: config.checkpoint_auth,
            auth_key: auth_key.clone(),
        };
        if config.checkpoint_auth == AuthMode::Authenticated {
            if let Some(k) = auth_key.clone() {
                c = c.with_auth(k);
            }
        }
        c
    });
    let outcome = ecm_run(
        &st.remaining,
        &params,
        absolute_budget,
        timeout,
        ckpt_cfg.as_ref(),
        resume_ecm,
        st.ops,
        &input,
        &config.config_hash(),
    )
    .map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    match outcome {
        EcmOutcome::Stage1Factor(f) => {
            if f <= BigUint::one() || f >= st.remaining || &st.remaining % &f != BigUint::zero() {
                return Err(FactorError::InvalidInput("ECM returned invalid factor".into()));
            }
            Ok(Some((f, EcmStage::Stage1)))
        }
        EcmOutcome::Stage2Factor(f) => {
            if f <= BigUint::one() || f >= st.remaining || &st.remaining % &f != BigUint::zero() {
                return Err(FactorError::InvalidInput("ECM returned invalid factor".into()));
            }
            Ok(Some((f, EcmStage::Stage2)))
        }
        EcmOutcome::NoFactor { operations, .. }
        | EcmOutcome::Interrupted { operations, .. } => {
            st.ops = operations.max(st.ops);
            Ok(None)
        }
        EcmOutcome::InvalidConfig(msg) => Err(FactorError::InvalidInput(msg)),
    }
}

fn run_qs(
    st: &mut State,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<Option<BigUint>, FactorError> {
    use babelprime_qs::{quadratic_sieve_with_deadline, QsError, QsParams};
    check(st, config, deadline)?;

    // Checked u64 → usize for relation/dependency limits.
    let max_relations = usize::try_from(config.qs_max_relations).map_err(|_| {
        FactorError::InvalidInput("qs_max_relations exceeds platform usize".into())
    })?;
    let max_dependencies = usize::try_from(config.qs_max_dependencies).map_err(|_| {
        FactorError::InvalidInput("qs_max_dependencies exceeds platform usize".into())
    })?;

    // QS soft budget: 0 means "use remaining global budget".
    // Global operation_budget == 0 means unlimited (FactorJobConfig contract).
    let remaining_global = if config.operation_budget == 0 {
        u64::MAX
    } else {
        config.operation_budget.saturating_sub(st.ops)
    };
    let qs_budget = if config.qs_operation_budget == 0 {
        remaining_global
    } else {
        config.qs_operation_budget.min(remaining_global)
    };
    // If the remaining budget is already zero under a finite global budget, surface exhaustion.
    if config.operation_budget > 0 && qs_budget == 0 {
        return Err(FactorError::BudgetExhausted);
    }

    let params = QsParams {
        factor_base_bound: config.qs_factor_base_bound,
        sieve_interval: config.qs_sieve_interval,
        max_relations,
        operation_budget: qs_budget,
        max_dependencies,
    };
    match quadratic_sieve_with_deadline(&st.remaining, &params, deadline) {
        Ok(out) => {
            st.ops = st.ops.saturating_add(out.operations);
            check(st, config, deadline)?;
            let f = out.factor;
            if f.is_one() || f == st.remaining {
                return Ok(None);
            }
            if &st.remaining % &f != BigUint::zero() {
                return Err(FactorError::Arithmetic(ArithmeticError::InvalidInput(
                    "QS returned non-divisor".into(),
                )));
            }
            Ok(Some(f))
        }
        // Account for QS work on every terminal path so global budget cannot be bypassed.
        Err(e @ QsError::BudgetExhausted(_)) => {
            st.ops = st.ops.saturating_add(e.operations());
            Err(FactorError::BudgetExhausted)
        }
        Err(e @ QsError::Timeout(_)) => {
            st.ops = st.ops.saturating_add(e.operations());
            Err(FactorError::Timeout)
        }
        Err(e @ QsError::NoFactor(_)) => {
            st.ops = st.ops.saturating_add(e.operations());
            Ok(None)
        }
        Err(QsError::InputTooSmall) => Ok(None),
        Err(QsError::InvalidConfig(msg)) | Err(QsError::LinAlg(msg)) => {
            Err(FactorError::InvalidInput(msg))
        }
    }
}
