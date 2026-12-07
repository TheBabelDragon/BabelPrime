//! BabelPrime CLI.

use babelprime_core::{
    factor_to_json, load_named_curve, parse_biguint, point_to_uncompressed_hex, primality_to_json,
    validate_point, validate_point_exact_order, verify_json, AffinePoint, AuthMode,
    CurveCommandResult, CurveDescriptor, FactorJobConfig, JacobianPoint, PublicPoint, VERSION,
};
use clap::{Parser, Subcommand, ValueEnum};
use std::io::{self, Read};
use std::path::PathBuf;
use std::process;

#[derive(Parser)]
#[command(
    name = "babelprime",
    version = VERSION,
    about = "Arbitrary-precision factorization, primality, and elliptic-curve research engine"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, ValueEnum)]
enum CheckpointAuthCli {
    /// SHA-256 integrity only (default, legacy-compatible).
    #[value(name = "integrity-only")]
    IntegrityOnly,
    /// Require HMAC-SHA-256; key from BABELPRIME_CHECKPOINT_KEY or _KEY_FILE.
    #[value(name = "required")]
    Required,
}

#[derive(Subcommand)]
enum Commands {
    /// Factor an integer (decimal or 0x hex). Output is JSON.
    Factor {
        input: String,
        #[arg(long, default_value_t = 0xB4B31)]
        seed: u64,
        #[arg(long, default_value_t = 30_000)]
        timeout_ms: u64,
        #[arg(long, default_value_t = 10_000_000)]
        budget: u64,
        #[arg(long, default_value_t = 16)]
        mr_rounds: u32,
        #[arg(long, default_value_t = true)]
        ecm: bool,
        #[arg(long, default_value_t = 2000)]
        ecm_b1: u64,
        /// Stage 2 bound (0 = Stage 1 only). Must be > B1 when non-zero.
        #[arg(long, default_value_t = 0)]
        ecm_b2: u64,
        #[arg(long, default_value_t = 20)]
        ecm_curves: u32,
        /// Write job checkpoint to this path on interruption.
        #[arg(long)]
        checkpoint: Option<String>,
        /// Resume from this checkpoint path.
        #[arg(long)]
        resume: Option<String>,
        /// Checkpoint write interval in operations (0 = default 50000).
        #[arg(long, default_value_t = 0)]
        checkpoint_interval: u64,
        /// Checkpoint authenticity policy.
        #[arg(long, value_enum, default_value_t = CheckpointAuthCli::IntegrityOnly)]
        checkpoint_auth: CheckpointAuthCli,
        /// Key identifier for authenticated checkpoints (secret from env/file).
        #[arg(long)]
        checkpoint_key_id: Option<String>,
    },
    /// Test primality (Miller–Rabin). Output is JSON.
    Primality {
        input: String,
        #[arg(long, default_value_t = 16)]
        rounds: u32,
        #[arg(long, default_value_t = 0xB4B31)]
        seed: u64,
    },
    /// Verify a factorization JSON result (stdin or file).
    Verify {
        #[arg(long)]
        file: Option<String>,
    },
    /// Elliptic-curve research commands (secp256k1 and generic short Weierstrass).
    Curve {
        #[command(subcommand)]
        action: CurveAction,
    },
    /// Print version and capability summary.
    Info,
}

#[derive(Subcommand)]
enum CurveAction {
    Info {
        #[arg(long, default_value = "secp256k1")]
        curve: String,
    },
    Validate {
        #[arg(long, default_value = "secp256k1")]
        curve: String,
        x: String,
        y: String,
    },
    Multiply {
        #[arg(long, default_value = "secp256k1")]
        curve: String,
        scalar: String,
        #[arg(long)]
        x: Option<String>,
        #[arg(long)]
        y: Option<String>,
    },
    CheckSubgroup {
        #[arg(long, default_value = "secp256k1")]
        curve: String,
        x: String,
        y: String,
    },
}

fn print_json(v: &impl serde::Serialize) {
    println!("{}", serde_json::to_string_pretty(v).unwrap());
}

fn curve_info(curve_id: &str) -> CurveCommandResult {
    match load_named_curve(curve_id) {
        Ok(params) => {
            let gen_aff = params.generator.to_affine().ok();
            let desc = CurveDescriptor::from_curve(
                curve_id,
                &params.curve,
                Some(&params.order),
                Some(&params.cofactor),
                gen_aff.as_ref(),
            );
            match serde_json::to_value(&desc) {
                Ok(v) => CurveCommandResult::ok(v),
                Err(e) => CurveCommandResult::err(e.to_string()),
            }
        }
        Err(e) => CurveCommandResult::err(e.to_string()),
    }
}

fn curve_validate(curve_id: &str, xs: &str, ys: &str) -> CurveCommandResult {
    let params = match load_named_curve(curve_id) {
        Ok(p) => p,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let x = match parse_biguint(xs) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let y = match parse_biguint(ys) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    match validate_point(&params.curve, &x, &y, None) {
        Ok(()) => {
            let pt = PublicPoint::from_affine(
                curve_id,
                &AffinePoint::Finite {
                    x: x.clone(),
                    y: y.clone(),
                },
            );
            CurveCommandResult::ok(serde_json::json!({
                "on_curve": true,
                "point": pt,
            }))
        }
        Err(e) => CurveCommandResult::err(e.to_string()),
    }
}

fn curve_multiply(
    curve_id: &str,
    scalar_s: &str,
    x_opt: Option<&str>,
    y_opt: Option<&str>,
) -> CurveCommandResult {
    let params = match load_named_curve(curve_id) {
        Ok(p) => p,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let k = match parse_biguint(scalar_s) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let base = match (x_opt, y_opt) {
        (None, None) => params.generator.clone(),
        (Some(xs), Some(ys)) => {
            let x = match parse_biguint(xs) {
                Ok(v) => v,
                Err(e) => return CurveCommandResult::err(e.to_string()),
            };
            let y = match parse_biguint(ys) {
                Ok(v) => v,
                Err(e) => return CurveCommandResult::err(e.to_string()),
            };
            match JacobianPoint::from_affine(&params.curve, x, y) {
                Ok(p) => p,
                Err(e) => return CurveCommandResult::err(e.to_string()),
            }
        }
        _ => {
            return CurveCommandResult::err(
                "both --x and --y must be supplied together (or omit both for generator)"
                    .to_string(),
            )
        }
    };
    let result = base.scalar_mul(&k);
    match result.to_affine() {
        Ok(aff) => {
            let pt = PublicPoint::from_affine(curve_id, &aff);
            let mut data = serde_json::json!({
                "point": pt,
            });
            if let Ok(hex) = point_to_uncompressed_hex(&aff) {
                data["uncompressed_sec1_hex"] = serde_json::Value::String(hex);
            }
            CurveCommandResult::ok(data)
        }
        Err(e) => CurveCommandResult::err(e.to_string()),
    }
}

fn curve_check_subgroup(curve_id: &str, xs: &str, ys: &str) -> CurveCommandResult {
    let params = match load_named_curve(curve_id) {
        Ok(p) => p,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let x = match parse_biguint(xs) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let y = match parse_biguint(ys) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    if params.cofactor != parse_biguint("1").expect("1") {
        return CurveCommandResult::err(String::from(
            "check-subgroup requires cofactor 1 for exact-order claims; use a dedicated API for h>1",
        ));
    }
    match validate_point_exact_order(&params.curve, &x, &y, &params.order) {
        Ok(()) => CurveCommandResult::ok(serde_json::json!({
            "on_curve": true,
            "in_subgroup": true,
            "exact_order": true,
            "cofactor": "0x1",
            "order": format!("0x{}", params.order.to_str_radix(16)),
            "assumption": "cofactor=1; nP=O and P!=O implies exact order n when n is prime",
        })),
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
            ecm,
            ecm_b1,
            ecm_b2,
            ecm_curves,
            checkpoint,
            resume,
            checkpoint_interval,
            checkpoint_auth,
            checkpoint_key_id,
        } => {
            let auth_mode = match checkpoint_auth {
                CheckpointAuthCli::IntegrityOnly => AuthMode::IntegrityOnly,
                CheckpointAuthCli::Required => AuthMode::Authenticated,
            };
            let config = FactorJobConfig {
                seed,
                timeout_ms,
                operation_budget: budget,
                mr_rounds,
                enable_ecm: ecm,
                ecm_b1,
                ecm_b2,
                ecm_max_curves: ecm_curves,
                checkpoint_path: checkpoint.map(PathBuf::from),
                resume_path: resume.map(PathBuf::from),
                checkpoint_interval_ops: checkpoint_interval,
                checkpoint_auth: auth_mode,
                checkpoint_key_id,
                ..Default::default()
            };
            match factor_to_json(&input, Some(config)) {
                Ok(out) => println!("{out}"),
                Err(e) => {
                    eprintln!("error: {e}");
                    process::exit(1);
                }
            }
        }
        Commands::Primality { input, rounds, seed } => {
            match primality_to_json(&input, rounds, seed) {
                Ok(out) => println!("{out}"),
                Err(e) => {
                    eprintln!("error: {e}");
                    process::exit(1);
                }
            }
        }
        Commands::Verify { file } => {
            let data = if let Some(path) = file {
                std::fs::read_to_string(path).unwrap_or_else(|e| {
                    eprintln!("error: {e}");
                    process::exit(1);
                })
            } else {
                let mut buf = String::new();
                io::stdin().read_to_string(&mut buf).unwrap_or_else(|e| {
                    eprintln!("error: {e}");
                    process::exit(1);
                });
                buf
            };
            match verify_json(&data) {
                Ok(v) => {
                    println!("{}", serde_json::to_string_pretty(&v).unwrap());
                }
                Err(e) => {
                    eprintln!("verification failed: {e}");
                    process::exit(1);
                }
            }
        }
        Commands::Curve { action } => {
            let result = match action {
                CurveAction::Info { curve } => curve_info(&curve),
                CurveAction::Validate { curve, x, y } => curve_validate(&curve, &x, &y),
                CurveAction::Multiply {
                    curve,
                    scalar,
                    x,
                    y,
                } => curve_multiply(&curve, &scalar, x.as_deref(), y.as_deref()),
                CurveAction::CheckSubgroup { curve, x, y } => curve_check_subgroup(&curve, &x, &y),
            };
            print_json(&result);
            if !result.success {
                process::exit(1);
            }
        }
        Commands::Info => {
            println!("BabelPrime {VERSION}");
            println!("package_version: {VERSION}");
            println!("result_schema_version: 0.1.0");
            println!("algorithm_version: 0.3.0");
            println!("checkpoint_schema_version: 0.3.0");
            println!(
                "algorithms: trial_division, perfect_power, miller_rabin, pollard_rho, pollard_p1, ecm_stage1, ecm_stage2"
            );
            println!("elliptic_curves: secp256k1 (arithmetic + validation; no ECDLP solver)");
            println!(
                "future (not operational): quadratic_sieve, gnfs, quantum_order_finding, ecdlp_solver"
            );
            println!(
                "checkpoint/resume: job-level + ECM curve-boundary + mid-curve scalar-mul; SHA-256 integrity + optional HMAC-SHA-256 authenticity"
            );
            println!(
                "checkpoint auth keys: BABELPRIME_CHECKPOINT_KEY or BABELPRIME_CHECKPOINT_KEY_FILE (never CLI argv)"
            );
            println!("security: BigUint arithmetic is not constant-time; research use only");
        }
    }
}
