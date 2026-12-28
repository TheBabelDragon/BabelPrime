//! Integration tests: submit → execute → verify → persist → recover.

use babelprime_factor::FactorJobConfig;
use babelprime_runtime::{resume_job, JobQueue, JobSpec, JobState, RuntimeConfig, Worker};
use std::fs;
use std::path::PathBuf;
use tempfile::tempdir;

fn cfg(dir: PathBuf) -> RuntimeConfig {
    RuntimeConfig {
        data_dir: dir,
        max_concurrent_jobs: 1,
        poll_interval_ms: 5,
        retry_budget_multiplier: 2.0,
        retry_timeout_multiplier: 2.0,
        worker_max_runtime_ms: 0,
    }
}

#[test]
fn submit_execute_verify_complete_persisted() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let rec = q.submit(JobSpec::new("143")).unwrap();
    assert_eq!(rec.state, JobState::Queued);
    assert!(q.job_path(&rec.id).exists());

    let w = Worker::new(q, "w");
    assert_eq!(w.run_once(1).unwrap(), 1);
    let done = w.queue().load(&rec.id).unwrap();
    assert_eq!(done.state, JobState::Completed);
    assert!(done.verification.as_ref().unwrap().passed);
    assert!(done.result.is_some());
    assert!(done.result_path.as_ref().unwrap().exists());
    assert!(done.strategy.is_some());
    assert!(!done.strategy.as_ref().unwrap().config_hash.is_empty());

    let q2 = JobQueue::open(cfg(path)).unwrap();
    assert_eq!(Worker::new(q2, "w2").run_once(5).unwrap(), 0);
}

#[test]
fn queue_persistence_across_restart() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let a = q.submit(JobSpec::new("15")).unwrap();
    let b = q.submit(JobSpec::new("21")).unwrap();
    drop(q);
    let q2 = JobQueue::open(cfg(path)).unwrap();
    assert_eq!(q2.list().unwrap().len(), 2);
    assert_eq!(q2.load(&a.id).unwrap().spec.input, "15");
    assert_eq!(q2.load(&b.id).unwrap().state, JobState::Queued);
}

#[test]
fn duplicate_claim_prevented() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let _ = q.submit(JobSpec::new("143")).unwrap();
    assert!(q.claim_next("w1").unwrap().is_some());
    assert!(q.claim_next("w2").unwrap().is_none());
}

#[test]
fn concurrent_workers_single_completion() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let rec = q.submit(JobSpec::new("143")).unwrap();
    let w1 = Worker::new(JobQueue::open(cfg(path.clone())).unwrap(), "w1");
    let w2 = Worker::new(JobQueue::open(cfg(path)).unwrap(), "w2");
    assert_eq!(w1.run_once(1).unwrap() + w2.run_once(1).unwrap(), 1);
    assert_eq!(w1.queue().load(&rec.id).unwrap().state, JobState::Completed);
}

#[test]
fn interrupt_resume_and_complete() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let rec = q.submit(JobSpec::new("91")).unwrap();
    let claimed = q.claim_next("w").unwrap().unwrap();
    assert_eq!(claimed.id, rec.id);
    q.mark_interrupted(&rec.id, "simulated crash").unwrap();
    assert_eq!(q.load(&rec.id).unwrap().state, JobState::Interrupted);
    assert_eq!(resume_job(&q, &rec.id).unwrap().state, JobState::Queued);
    Worker::new(q, "w-restart").run_once(1).unwrap();
    assert_eq!(
        JobQueue::open(cfg(path)).unwrap().load(&rec.id).unwrap().state,
        JobState::Completed
    );
}

#[test]
fn recover_stale_running_then_complete() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let rec = q.submit(JobSpec::new("91")).unwrap();
    let _ = q.claim_next("w").unwrap().unwrap();
    q.release_lock(&rec.id).unwrap();
    assert_eq!(q.recover_stale_claims().unwrap(), 1);
    assert_eq!(q.load(&rec.id).unwrap().state, JobState::Interrupted);
    resume_job(&q, &rec.id).unwrap();
    Worker::new(q, "recover").run_once(1).unwrap();
    assert_eq!(
        JobQueue::open(cfg(path)).unwrap().load(&rec.id).unwrap().state,
        JobState::Completed
    );
}

#[test]
fn cancel_rejects_terminal() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("91")).unwrap();
    assert_eq!(q.cancel(&rec.id).unwrap().state, JobState::Cancelled);
    assert!(q.cancel(&rec.id).is_err());
    assert_eq!(Worker::new(q, "w").run_once(1).unwrap(), 0);
}

#[test]
fn corrupted_record_quarantined() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    fs::write(q.config().jobs_dir().join("deadbeef.json"), "{not-json").unwrap();
    assert!(q.list().unwrap().is_empty());
    assert!(fs::read_dir(q.config().quarantine_dir())
        .unwrap()
        .next()
        .is_some());
}

#[test]
fn multi_job_batch() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    for n in ["15", "21", "33", "35", "143"] {
        q.submit(JobSpec::new(n)).unwrap();
    }
    let w = Worker::new(q, "batch");
    assert_eq!(w.run_once(10).unwrap(), 5);
    assert!(w
        .queue()
        .list()
        .unwrap()
        .iter()
        .all(|j| j.state == JobState::Completed));
}

#[test]
fn resource_exhaustion_not_completed() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let mut spec = JobSpec::new("455839");
    spec.max_attempts = 1;
    spec.config_override = Some(FactorJobConfig {
        operation_budget: 5,
        trial_bound: 1_000_000,
        enable_qs: false,
        ..Default::default()
    });
    let rec = q.submit(spec).unwrap();
    Worker::new(q, "w").run_once(1).unwrap();
    let done = JobQueue::open(cfg(path)).unwrap().load(&rec.id).unwrap();
    assert_ne!(done.state, JobState::Completed);
}

#[test]
fn queued_and_interrupted_survive_worker_restart() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let queued = q.submit(JobSpec::new("15")).unwrap();
    let interrupted = q.submit(JobSpec::new("21")).unwrap();
    let _ = q.claim_next("crash").unwrap().unwrap();
    q.release_lock(&interrupted.id).unwrap();
    q.release_lock(&queued.id).unwrap();
    let _ = q.recover_stale_claims();

    let q2 = JobQueue::open(cfg(path.clone())).unwrap();
    let w = Worker::new(q2, "restart");
    let n = w.run_once(10).unwrap();
    assert!(n >= 1);
    let w2 = Worker::new(JobQueue::open(cfg(dir.path().to_path_buf())).unwrap(), "drain");
    w2.run_once(10).unwrap();
    let q4 = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    assert_eq!(q4.load(&queued.id).unwrap().state, JobState::Completed);
    assert_eq!(q4.load(&interrupted.id).unwrap().state, JobState::Completed);
}
