pub fn factorize(
    n: &BigUint,
    config: &FactorJobConfig,
) -> Result<FactorizationResult, FactorError> {
    if n < &BigUint::from(2u32) {
        return Err(FactorError::InvalidInput("input must be >= 2".into()));
    }
    if config.mr_rounds == 0 {
        return Err(FactorError::InvalidInput("mr_rounds must be >= 1".into()));
    }

    let start = Instant::now();
    let deadline =
        (config.timeout_ms > 0).then(|| start + Duration::from_millis(config.timeout_ms));
    let input_canon = n.to_str_radix(10);

    let mut st = State::new(n.clone());
    let mut resume_ecm: Option<EcmCheckpointState> = None;

    if let Some(ref rpath) = config.resume_path {
        let env = load_job_checkpoint(rpath, &input_canon, config)?;
        st.ops = env.operations_consumed;
        st.remaining = parse_integer(&env.state.remaining)
            .map_err(|e| FactorError::InvalidInput(format!("checkpoint remaining: {e}")))?;
        st.factors.clear();
        for (p_s, exp) in &env.state.factors {
            let p = parse_integer(p_s)
                .map_err(|err| FactorError::InvalidInput(format!("checkpoint factor: {err}")))?;
            *st.factors.entry(p).or_insert(0) += *exp;
        }
        st.algorithms = env.state.algorithms_used.clone();
        if let Some(ref ecm) = env.state.ecm {
            validate_ecm_checkpoint(ecm, config)?;
            resume_ecm = Some(ecm.clone());
        }
    } else {
        while !st.remaining.bit(0) {
            check(&st, config, deadline)?;
            *st.factors.entry(2u32.into()).or_insert(0) += 1;
            st.remaining >>= 1u32;
            st.ops += 1;
            st.record("trial_division");
        }
    }

    let outcome = if st.remaining.is_one() {
        Ok(())
    } else {
        decompose(&mut st, config, deadline, resume_ecm)
    };

    let (timed_out, budget_hit) = match outcome {
        Ok(()) => (false, false),
        Err(FactorError::Timeout) => (true, false),
        Err(FactorError::BudgetExhausted) => (false, true),
        Err(e) => return Err(e),
    };

    if timed_out || budget_hit {
        if let Some(ref path) = config.checkpoint_path {
            let _ = save_job_checkpoint(
                path,
                &input_canon,
                config,
                &st.remaining,
                &st.factors,
                &st.algorithms,
                st.ops,
                None,
            );
        }
    }

    finalize(st, config, start, timed_out, budget_hit)
}

pub fn factorize_str(
    input: &str,
    config: Option<FactorJobConfig>,
) -> Result<FactorizationResult, FactorError> {
    let n = parse_integer(input).map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    factorize(&n, &config.unwrap_or_default())
}

fn validate_ecm_checkpoint(
    ecm: &EcmCheckpointState,
    config: &FactorJobConfig,
) -> Result<(), FactorError> {
    if ecm.b1 != config.ecm_b1 {
        return Err(FactorError::InvalidInput(format!(
            "ECM checkpoint B1 {} != config {}",
            ecm.b1, config.ecm_b1
        )));
    }
    let cfg_b2 = if config.ecm_b2 == 0 {
        None
    } else {
        Some(config.ecm_b2)
    };
    if ecm.b2 != cfg_b2 {
        return Err(FactorError::InvalidInput(format!(
            "ECM checkpoint B2 {:?} != config {:?}",
            ecm.b2, cfg_b2
        )));
    }
    if ecm.max_curves != config.ecm_max_curves {
        return Err(FactorError::InvalidInput(format!(
            "ECM checkpoint max_curves {} != config {}",
            ecm.max_curves, config.ecm_max_curves
        )));
    }
    if ecm.next_curve > ecm.max_curves || ecm.curves_completed > ecm.max_curves {
        return Err(FactorError::InvalidInput(
            "ECM checkpoint curve counters out of bounds".into(),
        ));
    }
    if ecm.curves_completed > ecm.next_curve {
        return Err(FactorError::InvalidInput(
            "ECM checkpoint: curves_completed > next_curve".into(),
        ));
    }
    Ok(())
}

fn check(
    st: &State,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<(), FactorError> {
    if let Some(dl) = deadline {
        if Instant::now() >= dl {
            return Err(FactorError::Timeout);
        }
    }
    if config.operation_budget > 0 && st.ops >= config.operation_budget {
        return Err(FactorError::BudgetExhausted);
    }
    Ok(())
}

fn decompose(
    st: &mut State,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
    resume_ecm: Option<EcmCheckpointState>,
) -> Result<(), FactorError> {
    check(st, config, deadline)?;
    if st.remaining.is_one() {
        return Ok(());
    }
    if st.depth >= config.max_depth {
        return Err(FactorError::BudgetExhausted);
    }

    st.ops += 10;
    check(st, config, deadline)?;
    if let Some((base, exp)) = perfect_power(&st.remaining) {
        st.record("perfect_power");
        st.ops += 40;
        let mut sub = State::new(base);
        sub.depth = st.depth + 1;
        sub.ops = st.ops;
        decompose(&mut sub, config, deadline, None)?;
        for (p, e) in sub.factors {
            *st.factors.entry(p).or_insert(0) += e * exp;
        }
        st.remaining = BigUint::one();
        st.ops = sub.ops;
        for a in sub.algorithms {
            st.record(&a);
        }
        return Ok(());
    }

    let ev = miller_rabin(&st.remaining, config.mr_rounds, config.seed)
        .map_err(|e| FactorError::Arithmetic(ArithmeticError::InvalidInput(e.to_string())))?;
    st.ops += config.mr_rounds as u64 * 5;
    check(st, config, deadline)?;
    match ev.status {
        PrimalityStatus::ProvenPrime | PrimalityStatus::ProbablePrime { .. } => {
            *st.factors.entry(st.remaining.clone()).or_insert(0) += 1;
            st.remaining = BigUint::one();
            st.record("miller_rabin");
            return Ok(());
        }
        _ => {}
    }

    if let Some(f) = trial(&st.remaining, config.trial_bound, &mut st.ops, config, deadline)? {
        st.record("trial_division");
        divide_out(st, &f, config, deadline)?;
        return decompose(st, config, deadline, None);
    }

    if config.enable_rho {
        if let Some(f) =
            rho(&st.remaining, config.seed.wrapping_add(st.ops), &mut st.ops, config, deadline)?
        {
            st.record("pollard_rho");
            divide_out(st, &f, config, deadline)?;
            return decompose(st, config, deadline, None);
        }
    }

    if config.enable_p1 {
        if let Some(f) = p1(&st.remaining, config.seed, &mut st.ops, config, deadline)? {
            st.record("pollard_p1");
            divide_out(st, &f, config, deadline)?;
            return decompose(st, config, deadline, None);
        }
    }

    if config.enable_ecm {
        if let Some((f, stage)) = run_ecm(st, config, deadline, resume_ecm)? {
            match stage {
                EcmStage::Stage1 => st.record("ecm_stage1"),
                EcmStage::Stage2 => st.record("ecm_stage2"),
            }
            divide_out(st, &f, config, deadline)?;
            return decompose(st, config, deadline, None);
        }
    }

    if config.enable_qs {
        if let Some(f) = run_qs(st, config, deadline)? {
            st.record("quadratic_sieve");
            divide_out(st, &f, config, deadline)?;
            return decompose(st, config, deadline, None);
        }
    }

    Ok(())
}

fn divide_out(
    st: &mut State,
    f: &BigUint,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<(), FactorError> {
    if f.is_one() || f >= &st.remaining {
        return Ok(());
    }
    while &st.remaining % f == BigUint::zero() {
        check(st, config, deadline)?;
        *st.factors.entry(f.clone()).or_insert(0) += 1;
        st.remaining /= f;
        st.ops += 1;
    }
    Ok(())
}
