//! BabelPrime CLI.

use babelprime_core::{factor_to_json, primality_to_json, verify_json, FactorJobConfig, VERSION};
use clap::{Parser, Subcommand};
use std::io::{self, Read};
use std::path::PathBuf;
use std::process;

#[derive(Parser)]
#[command(name = "babelprime", version = VERSION, about = "Arbitrary-precision factorization and primality engine")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Factor an integer (decimal or 0x hex). Output is JSON
    Factor {
        /// Integer to factor
        input: String,
        /// Deterministic RNG seed
        #[arg(long, default_value_t = 0xB4B31)]
        seed: u64,
        /// Wall-clock timeout in milliseconds (0 = unlimited)
        #[arg(long, default_value_t = 30_000)]
        timeout_ms: u64,
        /// Enable ECM Stage 1
        #[arg(long, default_value_t = true)]
        ecm: bool,
        /// Disable ECM
        #[arg(long)]
        no_ecm: bool,
        /// Write checkpoint path
        #[arg(long)]
        checkpoint: Option<PathBuf>,
        /// Resume from checkpoint path
        #[arg(long)]
        resume: Option<PathBuf>,
    },
    /// Test primality (Miller–Rabin). Output is JSON
    Primality {
        /// Integer to test
        input: String,
        /// Miller–Rabin rounds
        #[arg(long, default_value_t = 16)]
        rounds: u32,
        /// Deterministic RNG seed
        #[arg(long, default_value_t = 42)]
        seed: u64,
    },
    /// Verify a factorization JSON result (stdin or file)
    Verify {
        /// Path to JSON file (default: stdin)
        file: Option<PathBuf>,
    },
    /// Print version and capability summary
    Info,
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Factor {
            input,
            seed,
            timeout_ms,
            ecm,
            no_ecm,
            checkpoint,
            resume,
        } => {
            let enable_ecm = if no_ecm { false } else { ecm };
            let cfg = FactorJobConfig {
                seed,
                timeout_ms: if timeout_ms == 0 { None } else { Some(timeout_ms) },
                enable_ecm,
                checkpoint_path: checkpoint,
                resume_path: resume,
                ..Default::default()
            };
            match factor_to_json(&input, &cfg) {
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
        Commands::Info => {
            println!("babelprime {VERSION}");
            println!("schema_version: 0.1.0");
            println!("operational: trial_division, miller_rabin, ecm_stage1");
            println!(
                "future (not operational): ecm_stage2, quadratic_sieve, gnfs, quantum_order_finding"
            );
            println!("checkpoint/resume: job-level + ECM curve-boundary; SHA-256 integrity");
        }
    }
}
