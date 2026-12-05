//! BabelPrime CLI.

use babelprime_core::{factor_to_json, primality_to_json, verify_json, FactorJobConfig, VERSION};
use clap::{Parser, Subcommand};
use std::io::{self, Read};
use std::path::PathBuf;
use std::process;

#[derive(Parser)]
#[command(name = "babelprime", version = VERSION, about = "Deterministic integer factorization")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Factor an integer (decimal or hex 0x...)
    Factor {
        /// Integer to factor
        input: String,
        /// Miller-Rabin rounds
        #[arg(long, default_value_t = 64)]
        mr_rounds: u32,
        /// RNG seed
        #[arg(long, default_value_t = 0)]
        seed: u64,
        /// Enable ECM Stage 1
        #[arg(long, default_value_t = true)]
        enable_ecm: bool,
        /// ECM B1 bound
        #[arg(long, default_value_t = 10000)]
        ecm_b1: u64,
        /// Max ECM curves
        #[arg(long, default_value_t = 25)]
        ecm_curves: u32,
        /// Absolute time budget in milliseconds (0 = unlimited)
        #[arg(long, default_value_t = 0)]
        timeout_ms: u64,
        /// Write checkpoint path
        #[arg(long)]
        checkpoint: Option<PathBuf>,
        /// Resume from checkpoint path
        #[arg(long)]
        resume: Option<PathBuf>,
    },
    /// Primality test
    Primality {
        input: String,
        #[arg(long, default_value_t = 64)]
        rounds: u32,
        #[arg(long, default_value_t = 0)]
        seed: u64,
    },
    /// Verify a factorization JSON result
    Verify {
        /// Path to JSON file (stdin if omitted)
        file: Option<PathBuf>,
    },
    /// Show version and algorithm status
    Version,
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Factor {
            input,
            mr_rounds,
            seed,
            enable_ecm,
            ecm_b1,
            ecm_curves,
            timeout_ms,
            checkpoint,
            resume,
        } => {
            let config = FactorJobConfig {
                mr_rounds,
                seed,
                enable_ecm,
                ecm_b1,
                ecm_curves,
                timeout_ms: if timeout_ms == 0 { None } else { Some(timeout_ms) },
                checkpoint_path: checkpoint,
                resume_path: resume,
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
                    eprintln!("error reading file: {e}");
                    process::exit(1);
                })
            } else {
                let mut buf = String::new();
                io::stdin().read_to_string(&mut buf).unwrap_or_else(|e| {
                    eprintln!("error reading stdin: {e}");
                    process::exit(1);
                });
                buf
            };
            match verify_json(&data) {
                Ok(out) => println!("{out}"),
                Err(e) => {
                    eprintln!("error: {e}");
                    process::exit(1);
                }
            }
        }
        Commands::Version => {
            println!("babelprime {VERSION}");
            println!("algorithms: trial_division, pollard_rho, ecm_stage1");
            println!(
                "future (not operational): ecm_stage2, quadratic_sieve, gnfs, quantum_order_finding"
            );
            println!("checkpoint/resume: job-level + ECM curve-boundary; SHA-256 integrity");
        }
    }
}
