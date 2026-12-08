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

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Info => {
            print_json(&serde_json::json!({
                "name": "babelprime",
                "version": VERSION,
            }));
        }
        _ => {
            eprintln!("API main partially restored - full restore pending");
            process::exit(1);
        }
    }
}
