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
                &AffinePoint::Finite { x: x.clone(), y: y.clone() },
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
    scalar: &str,
    x: Option<&str>,
    y: Option<&str>,
) -> CurveCommandResult {
    let params = match load_named_curve(curve_id) {
        Ok(p) => p,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let k = match parse_biguint(scalar) {
        Ok(v) => v,
        Err(e) => return CurveCommandResult::err(e.to_string()),
    };
    let base = match (x, y) {
        (None, None) => params.generator.clone(),
        (Some(xs), Some(ys)) => {
            let xv = match parse_biguint(xs) {
                Ok(v) => v,
                Err(e) => return CurveCommandResult::err(e.to_string()),
            };
            let yv = match parse_biguint(ys) {
                Ok(v) => v,
                Err(e) => return CurveCommandResult::err(e.to_string()),
            };
            if let Err(e) = validate_point(&params.curve, &xv, &yv, None) {
                return CurveCommandResult::err(e.to_string());
            }
            JacobianPoint::from_affine(&AffinePoint::Finite { x: xv, y: yv }, &params.curve)
        }
        _ => return CurveCommandResult::err("provide both x and y, or neither".into()),
    };
    match params.curve.scalar_mul(&base, &k) {
        Ok(res) => match res.to_affine() {
            Ok(aff) => {
                let mut out = serde_json::Map::new();
                out.insert("x".into(), serde_json::Value::String(aff.x().to_str_radix(10)));
                out.insert("y".into(), serde_json::Value::String(aff.y().to_str_radix(10)));
                if let Ok(hex) = point_to_uncompressed_hex(&aff) {
                    out.insert("uncompressed_hex".into(), serde_json::Value::String(hex));
                }
                CurveCommandResult::ok(serde_json::Value::Object(out))
            }
            Err(e) => CurveCommandResult::err(e.to_string()),
        },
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
    match validate_point_exact_order(&params.curve, &x, &y, &params.order, &params.cofactor) {
        Ok(ok) => CurveCommandResult::ok(serde_json::json!({ "exact_order": ok })),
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
                budget,
                mr_rounds,
                enable_ecm: ecm,
                ecm_b1,
                ecm_b2: if ecm_b2 == 0 { None } else { Some(ecm_b2) },
                ecm_max_curves: ecm_curves,
                checkpoint_path: checkpoint.map(PathBuf::from),
                resume_path: resume.map(PathBuf::from),
                checkpoint_interval_ops: if checkpoint_interval == 0 {
                    50_000
                } else {
                    checkpoint_interval
                },
                checkpoint_auth: auth_mode,
                checkpoint_key_id,
            };
            match babelprime_core::run_factor_job(&input, &config) {
                Ok(result) => print_json(&factor_to_json(&result)),
                Err(e) => {
                    eprintln!("{e}");
                    process::exit(1);
                }
            }
        }
        Commands::Primality { input, rounds, seed } => {
            match babelprime_core::run_primality(&input, rounds, seed) {
                Ok(r) => print_json(&primality_to_json(&r)),
                Err(e) => {
                    eprintln!("{e}");
                    process::exit(1);
                }
            }
        }
        Commands::Verify { file } => {
            let text = match file {
                Some(p) => std::fs::read_to_string(p).unwrap_or_else(|e| {
                    eprintln!("{e}");
                    process::exit(1);
                }),
                None => {
                    let mut s = String::new();
                    io::stdin().read_to_string(&mut s).unwrap();
                    s
                }
            };
            match verify_json(&text) {
                Ok(v) => print_json(&v),
                Err(e) => {
                    eprintln!("{e}");
                    process::exit(1);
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
                process::exit(1);
            }
        }
        Commands::Info => {
            print_json(&serde_json::json!({
                "name": "babelprime",
                "version": VERSION,
                "schema_version": babelprime_factor::SCHEMA_VERSION,
                "algorithm_version": babelprime_factor::ALGORITHM_VERSION,
            }));
            println!("security: BigUint arithmetic is not constant-time; research use only");
        }
    }
}
