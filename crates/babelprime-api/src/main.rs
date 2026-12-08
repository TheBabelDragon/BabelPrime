//! BabelPrime CLI.

use babelprime_core::{
    factor_to_json, load_named_curve, parse_biguint, point_to_json, verify_factorization_json,
    AffinePoint, CurveCommandResult, FactorJobConfig, FactorJobRunner, NamedCurveRegistry,
    PublicPoint,
};
use babelprime_checkpoint::AuthMode;
use clap::{Parser, Subcommand, ValueEnum};
use num_bigint::BigUint;
use num_traits::Zero;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(name = "babelprime", version, about = "Verifiable integer factorization toolkit")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Factor an integer
    Factor {
        /// Decimal or 0x-hex integer
        input: String,
        #[arg(long, default_value_t = 0xB4B31)]
        seed: u64,
        #[arg(long, default_value_t = 30_000)]
        timeout_ms: u64,
        #[arg(long, default_value_t = 10_000_000)]
        budget: u64,
        #[arg(long, default_value_t = 16)]
        mr_rounds: u32,
        #[arg(long, default_value_t = 100_000)]
        trial_bound: u64,
        #[arg(long, default_value_t = true)]
        enable_rho: bool,
        #[arg(long, default_value_t = true)]
        enable_p1: bool,
        #[arg(long, default_value_t = true)]
        enable_ecm: bool,
        #[arg(long, default_value_t = 2_000)]
        ecm_b1: u64,
        /// ECM Stage 2 bound (0 = Stage 1 only)
        #[arg(long, default_value_t = 0)]
        ecm_b2: u64,
        #[arg(long, default_value_t = 20)]
        ecm_max_curves: u32,
        #[arg(long)]
        checkpoint: Option<PathBuf>,
        #[arg(long)]
        resume: Option<PathBuf>,
        #[arg(long, default_value_t = 50_000)]
        checkpoint_interval: u64,
        #[arg(long, value_enum, default_value_t = CliAuthMode::IntegrityOnly)]
        checkpoint_auth: CliAuthMode,
        #[arg(long)]
        checkpoint_key_id: Option<String>,
        #[arg(long, default_value_t = 32)]
        max_depth: u32,
    },
    /// Verify a factorization JSON result
    Verify {
        /// Path to JSON result, or '-' for stdin
        path: String,
    },
    /// Named-curve operations
    Curve {
        #[command(subcommand)]
        action: CurveAction,
    },
    /// Print build/schema info
    Info,
}

#[derive(Debug, Clone, ValueEnum)]
enum CliAuthMode {
    IntegrityOnly,
    Authenticated,
}

impl From<CliAuthMode> for AuthMode {
    fn from(v: CliAuthMode) -> Self {
        match v {
            CliAuthMode::IntegrityOnly => AuthMode::IntegrityOnly,
            CliAuthMode::Authenticated => AuthMode::Authenticated,
        }
    }
}

#[derive(Debug, Subcommand)]
enum CurveAction {
    Info { curve: String },
    Validate { curve: String, x: String, y: String },
    Multiply {
        curve: String,
        scalar: String,
        x: Option<String>,
        y: Option<String>,
    },
    CheckSubgroup { curve: String, x: String, y: String },
}

fn print_json(v: &impl serde::Serialize) {
    println!("{}", serde_json::to_string_pretty(v).expect("serialize"));
}

fn curve_info(curve_id: &str) -> CurveCommandResult {
    match load_named_curve(curve_id) {
        Ok(c) => CurveCommandResult::ok(serde_json::json!({
            "id": c.id,
            "name": c.name,
            "field_bits": c.field_bits,
            "order_bits": c.order_bits,
            "cofactor": c.cofactor.to_string(),
        })),
        Err(e) => CurveCommandResult::err(e.to_string()),
    }
}

fn curve_validate(curve_id: &str, xs: &str, ys: &str) -> CurveCommandResult {
    let x = match parse_biguint(xs) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e),
    };
    let y = match parse_biguint(ys) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e),
    };
    let curve = match load_named_curve(curve_id) {
        Ok(c) => c,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    match curve.validate_affine(&x, &y) {
        Ok(()) => {
            let pt = PublicPoint::from_affine(
                curve_id,
                &AffinePoint::Finite { x: x.clone(), y: y.clone() },
            );
            CurveCommandResult::ok(serde_json::json!({
                "on_curve": true,
                "point": point_to_json(&pt),
            }))
        }
        Err(e) => CurveCommandResult::err(e.to_string()),
    }
}

fn curve_multiply(
    curve_id: &str,
    scalar_s: &str,
    xs: Option<&str>,
    ys: Option<&str>,
) -> CurveCommandResult {
    let curve = match load_named_curve(curve_id) {
        Ok(c) => c,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let k = match parse_biguint(scalar_s) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e),
    };
    let base = match (xs, ys) {
        (Some(xs), Some(ys)) => {
            let x = match parse_biguint(xs) {
                Ok(v) => v,
                Err(e) => return CurveCommandResult::err(e),
            };
            let y = match parse_biguint(ys) {
                Ok(v) => v,
                Err(e) => return CurveCommandResult::err(e),
            };
            if let Err(e) = curve.validate_affine(&x, &y) {
                return CurveCommandResult::err(e.to_string());
            }
            AffinePoint::Finite { x, y }
        }
        (None, None) => curve.generator.clone(),
        _ => return CurveCommandResult::err("provide both x and y, or neither for generator".into()),
    };
    match curve.scalar_mul(&base, &k) {
        Ok(res) => CurveCommandResult::ok(point_to_json(&PublicPoint::from_affine(curve_id, &res))),
        Err(e) => CurveCommandResult::err(e.to_string()),
    }
}

fn curve_check_subgroup(curve_id: &str, xs: &str, ys: &str) -> CurveCommandResult {
    let curve = match load_named_curve(curve_id) {
        Ok(c) => c,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let x = match parse_biguint(xs) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e),
    };
    let y = match parse_biguint(ys) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e),
    };
    if let Err(e) = curve.validate_affine(&x, &y) {
        return CurveCommandResult::err(e.to_string());
    }
    let pt = AffinePoint::Finite { x, y };
    match curve.point_order_check(&pt) {
        Ok(true) => CurveCommandResult::ok(serde_json::json!({ "in_prime_subgroup": true })),
        Ok(false) => CurveCommandResult::ok(serde_json::json!({ "in_prime_subgroup": false })),
        Err(e) => CurveCommandResult::err(e.to_string()),
    }
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Factor {
            input,
            seed,
            timeout_ms,
            budget,
            mr_rounds,
            trial_bound,
            enable_rho,
            enable_p1,
            enable_ecm,
            ecm_b1,
            ecm_b2,
            ecm_max_curves,
            checkpoint,
            resume,
            checkpoint_interval,
            checkpoint_auth,
            checkpoint_key_id,
            max_depth,
        } => {
            let config = FactorJobConfig {
                seed,
                timeout_ms,
                operation_budget: budget,
                mr_rounds,
                trial_bound,
                enable_rho,
                enable_p1,
                enable_ecm,
                ecm_b1,
                ecm_b2,
                ecm_max_curves,
                checkpoint_path: checkpoint,
                resume_path: resume,
                checkpoint_interval_ops: checkpoint_interval,
                checkpoint_auth: checkpoint_auth.into(),
                checkpoint_key_id,
                max_depth,
            };
            match FactorJobRunner::run(&input, &config) {
                Ok(result) => print_json(&factor_to_json(&result)),
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Commands::Verify { path } => {
            let text = if path == "-" {
                use std::io::Read;
                let mut s = String::new();
                std::io::stdin().read_to_string(&mut s).expect("stdin");
                s
            } else {
                std::fs::read_to_string(&path).expect("read result")
            };
            match verify_factorization_json(&text) {
                Ok(v) => print_json(&v),
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Commands::Curve { action } => {
            let result = match action {
                CurveAction::Info { curve } => curve_info(&curve),
                CurveAction::Validate { curve, x, y } => curve_validate(&curve, &x, &y),
                CurveAction::Multiply { curve, scalar, x, y } => {
                    curve_multiply(&curve, &scalar, x.as_deref(), y.as_deref())
                }
                CurveAction::CheckSubgroup { curve, x, y } => curve_check_subgroup(&curve, &x, &y),
            };
            print_json(&result);
            if !result.ok {
                std::process::exit(1);
            }
        }
        Commands::Info => {
            print_json(&serde_json::json!({
                "name": "babelprime",
                "version": env!("CARGO_PKG_VERSION"),
                "schema_version": babelprime_factor::SCHEMA_VERSION,
                "algorithm_version": babelprime_factor::ALGORITHM_VERSION,
                "curves": NamedCurveRegistry::default().ids(),
            }));
        }
    }
}
