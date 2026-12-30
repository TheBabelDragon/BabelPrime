//! Integration tests for lease-fenced, cancel-safe autonomous runtime.
use babelprime_factor::FactorJobConfig;
use babelprime_runtime::types::{now_ms, parse_job_input};
use babelprime_runtime::{resume_job, EventLog, JobEventKind, JobQueue, JobSpec, JobState, RuntimeConfig, StrategyProfile, Worker};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;
use tempfile::tempdir;

fn cfg(dir: PathBuf) -> RuntimeConfig {
    RuntimeConfig {
        data_dir: dir,
        max_concurrent_jobs: 1,
        poll_interval_ms: 1,
        lease_timeout_ms: 5_000,
        ..Default::default()
    }
}

#[test]
fn submit_and_run_small() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let mut spec = JobSpec::new("143");
    spec.profile = StrategyProfile::Baseline;
    let id = q.submit(spec).unwrap();
    let n = Worker::new(q.clone(), "t1").run_once(1).unwrap();
    assert_eq!(n, 1);
    let rec = q.load(&id).unwrap();
    assert!(matches!(rec.state, JobState::Completed | JobState::Partial | JobState::Failed));
}

#[test]
fn parse_job_input_rejects_garbage() {
    assert!(parse_job_input("").is_err());
    assert!(parse_job_input("0x").is_err());
    assert!(parse_job_input("xyz").is_err());
    assert!(parse_job_input("143").is_ok());
    assert!(parse_job_input("0x8f").is_ok());
}

#[test]
fn cancel_while_queued() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let id = q.submit(JobSpec::new("143")).unwrap();
    q.cancel(&id).unwrap();
    let rec = q.load(&id).unwrap();
    assert_eq!(rec.state, JobState::Cancelled);
}

#[test]
fn two_workers_do_not_double_claim() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    for _ in 0..4 {
        q.submit(JobSpec::new("143")).unwrap();
    }
    let w1 = Worker::new(JobQueue::open(cfg(path.clone())).unwrap(), "a");
    let w2 = Worker::new(JobQueue::open(cfg(path)).unwrap(), "b");
    let n1 = w1.run_once(2).unwrap();
    let n2 = w2.run_once(2).unwrap();
    assert_eq!(n1 + n2, 4);
}
