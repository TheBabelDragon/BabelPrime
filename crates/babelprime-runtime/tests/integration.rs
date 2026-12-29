//! Integration tests for lease-fenced, cancel-safe autonomous runtime.
use babelprime_factor::FactorJobConfig;
use babelprime_runtime::types::{now_ms, parse_job_input};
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
        lease_timeout_ms: 200,
    }
}
#[test]
fn submit_execute_verify_complete_persisted() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let rec = q.submit(JobSpec::new("143")).unwrap();
    assert_eq!(rec.state, JobState::Queued);
    let w = Worker::new(q, "w");
    assert_eq!(w.run_once(1).unwrap(), 1);
    let done = w.queue().load(&rec.id).unwrap();
    assert_eq!(done.state, JobState::Completed);
    assert!(done.verification.as_ref().unwrap().passed);
    assert!(done.result.is_some());
    assert!(!done.strategy.as_ref().unwrap().config_hash.is_empty());
    assert_eq!(
        Worker::new(JobQueue::open(cfg(path)).unwrap(), "w2")
            .run_once(5)
            .unwrap(),
        0
    );
}
#[test]
fn queue_persistence_across_restart() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let a = q.submit(JobSpec::new("15")).unwrap();
    let _ = q.submit(JobSpec::new("21")).unwrap();
    drop(q);
    let q2 = JobQueue::open(cfg(path)).unwrap();
    assert_eq!(q2.list().unwrap().len(), 2);
    assert_eq!(q2.load(&a.id).unwrap().spec.input, "15");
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
    let _ = q.claim_next("w").unwrap().unwrap();
    q.mark_interrupted(&rec.id, "simulated crash").unwrap();
    assert_eq!(q.load(&rec.id).unwrap().state, JobState::Interrupted);
    resume_job(&q, &rec.id).unwrap();
    Worker::new(q, "w-restart").run_once(1).unwrap();
    assert_eq!(
        JobQueue::open(cfg(path)).unwrap().load(&rec.id).unwrap().state,
        JobState::Completed
    );
}
#[test]
fn abandoned_worker_recovery_with_surviving_lock() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let mut conf = cfg(path.clone());
    conf.lease_timeout_ms = 50;
    let q = JobQueue::open(conf).unwrap();
    let rec = q.submit(JobSpec::new("91")).unwrap();
    let _ = q.claim_next("dead-worker").unwrap().unwrap();
    assert!(q.lock_path(&rec.id).exists());
    let mut lease = q.read_lease(&rec.id).unwrap().unwrap();
    lease.heartbeat_ms = now_ms().saturating_sub(10_000);
    q.write_lease(&rec.id, &lease).unwrap();
    assert!(q.lock_path(&rec.id).exists());
    assert_eq!(q.recover_stale_claims().unwrap(), 1);
    assert_eq!(q.load(&rec.id).unwrap().state, JobState::Interrupted);
    assert!(!q.lock_path(&rec.id).exists());
    resume_job(&q, &rec.id).unwrap();
    Worker::new(q, "reclaim").run_once(1).unwrap();
    assert_eq!(
        JobQueue::open(cfg(path)).unwrap().load(&rec.id).unwrap().state,
        JobState::Completed
    );
}
#[test]
fn active_worker_lease_not_stolen() {
    let dir = tempdir().unwrap();
    let mut conf = cfg(dir.path().to_path_buf());
    conf.lease_timeout_ms = 60_000;
    let q = JobQueue::open(conf).unwrap();
    let _ = q.submit(JobSpec::new("143")).unwrap();
    let claimed = q.claim_next("alive").unwrap().unwrap();
    assert_eq!(claimed.state, JobState::Running);
    assert_eq!(q.recover_stale_claims().unwrap(), 0);
    assert_eq!(q.load(&claimed.id).unwrap().state, JobState::Running);
    assert!(q.claim_next("thief").unwrap().is_none());
}
#[test]
fn lease_mismatch_blocks_foreign_finish() {
    let dir = tempdir().unwrap();
    let mut conf = cfg(dir.path().to_path_buf());
    conf.lease_timeout_ms = 60_000;
    let q = JobQueue::open(conf).unwrap();
    let rec = q.submit(JobSpec::new("35")).unwrap();
    let claimed = q.claim_next("owner").unwrap().unwrap();
    let token = claimed.lease_token.clone().unwrap_or_default();
    assert!(!q
        .release_lock_if_owner(&rec.id, "foreign", "wrong-token")
        .unwrap());
    assert!(q.lock_path(&rec.id).exists());
    assert!(q.release_lock_if_owner(&rec.id, "owner", &token).unwrap());
}
#[test]
fn cancel_does_not_release_active_foreign_lease() {
    let dir = tempdir().unwrap();
    let mut conf = cfg(dir.path().to_path_buf());
    conf.lease_timeout_ms = 60_000;
    let q = JobQueue::open(conf).unwrap();
    let rec = q.submit(JobSpec::new("35")).unwrap();
    let _ = q.claim_next("owner").unwrap().unwrap();
    assert!(q.lock_path(&rec.id).exists());
    q.cancel(&rec.id).unwrap();
    assert!(q.lock_path(&rec.id).exists());
    assert_eq!(q.load(&rec.id).unwrap().state, JobState::Cancelled);
}
#[test]
fn cancellation_during_execution_not_overwritten() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("91")).unwrap();
    let claimed = q.claim_next("w").unwrap().unwrap();
    let token = claimed.lease_token.clone().unwrap_or_default();
    q.cancel(&rec.id).unwrap();
    assert_eq!(q.load(&rec.id).unwrap().state, JobState::Cancelled);
    let mut job = claimed;
    job.attempt_count = 1;
    assert!(matches!(
        q.commit_if_running(&mut job, "w", &token),
        Err(babelprime_runtime::RuntimeError::Cancelled)
    ));
    assert!(q.release_lock_if_owner(&rec.id, "w", &token).unwrap());
    assert_eq!(q.load(&rec.id).unwrap().state, JobState::Cancelled);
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
fn invalid_decimal_and_hex_input_rejected() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    assert!(q.submit(JobSpec::new("12abc")).is_err());
    assert!(q.submit(JobSpec::new("0x")).is_err());
    assert!(q.submit(JobSpec::new("0xZZ")).is_err());
    assert!(q.submit(JobSpec::new("")).is_err());
    assert!(parse_job_input("0x10").is_ok());
    assert!(parse_job_input("42").is_ok());
    assert!(parse_job_input("not-a-number").is_err());
}
#[test]
fn worker_error_propagation_accurate_counts() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let rec = q.submit(JobSpec::new("91")).unwrap();
    let claimed = q.claim_next("w").unwrap().unwrap();
    q.cancel(&rec.id).unwrap();
    let w = Worker::new(JobQueue::open(cfg(path.clone())).unwrap(), "w");
    assert_eq!(w.run_once(5).unwrap(), 0);
    let _ = w.queue().release_lock_if_owner(
        &rec.id,
        "w",
        claimed.lease_token.as_deref().unwrap_or(""),
    );
    assert_eq!(w.run_once(5).unwrap(), 0);
    assert_eq!(
        JobQueue::open(cfg(path)).unwrap().load(&rec.id).unwrap().state,
        JobState::Cancelled
    );
}
#[test]
fn lock_cleanup_after_successful_run() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let rec = q.submit(JobSpec::new("15")).unwrap();
    Worker::new(q, "w").run_once(1).unwrap();
    let q2 = JobQueue::open(cfg(path)).unwrap();
    assert!(!q2.lock_path(&rec.id).exists());
    assert_eq!(q2.load(&rec.id).unwrap().state, JobState::Completed);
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
    assert!(done.verification.is_none() || !done.verification.as_ref().unwrap().passed);
}
#[test]
fn schema_mismatch_quarantined() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("15")).unwrap();
    let path = q.job_path(&rec.id);
    let text = fs::read_to_string(&path)
        .unwrap()
        .replacen("runtime-0.1.0", "other-1.0", 1);
    fs::write(&path, text).unwrap();
    assert!(q.load(&rec.id).is_err());
    assert!(fs::read_dir(q.config().quarantine_dir())
        .unwrap()
        .next()
        .is_some());
}
#[test]
fn mismatched_id_filename_quarantined() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("15")).unwrap();
    let old = q.job_path(&rec.id);
    let new = q.config().jobs_dir().join("aaaaaaaaaaaaaaaa.json");
    fs::rename(&old, &new).unwrap();
    let _ = JobQueue::open(cfg(dir.path().to_path_buf()))
        .unwrap()
        .list();
    assert!(fs::read_dir(
        JobQueue::open(cfg(dir.path().to_path_buf()))
            .unwrap()
            .config()
            .quarantine_dir()
    )
    .unwrap()
    .next()
    .is_some());
}
#[test]
fn priority_ordering_respected() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let mut low = JobSpec::new("15");
    low.priority = 1;
    let mut high = JobSpec::new("21");
    high.priority = 100;
    q.submit(low).unwrap();
    q.submit(high).unwrap();
    let claimed = q.claim_next("w").unwrap().unwrap();
    assert_eq!(claimed.spec.input, "21");
}
#[test]
fn queued_and_interrupted_survive_worker_restart() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let queued = q.submit(JobSpec::new("15")).unwrap();
    let to_interrupt = q.submit(JobSpec::new("21")).unwrap();
    let claimed = q.claim_next("crash").unwrap().unwrap();
    let interrupted_id = claimed.id.clone();
    let mut lease = q.read_lease(&interrupted_id).unwrap().unwrap();
    lease.heartbeat_ms = now_ms().saturating_sub(10_000);
    q.write_lease(&interrupted_id, &lease).unwrap();
    assert_eq!(q.recover_stale_claims().unwrap(), 1);
    assert_eq!(
        q.load(&interrupted_id).unwrap().state,
        JobState::Interrupted
    );
    let remaining = if interrupted_id == queued.id {
        to_interrupt.id.clone()
    } else {
        queued.id.clone()
    };
    assert_eq!(q.load(&remaining).unwrap().state, JobState::Queued);
    let q2 = JobQueue::open(cfg(path.clone())).unwrap();
    let w = Worker::new(q2, "restart");
    assert_eq!(w.run_once(10).unwrap(), 2);
    let q4 = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    assert_eq!(q4.load(&queued.id).unwrap().state, JobState::Completed);
    assert_eq!(q4.load(&to_interrupt.id).unwrap().state, JobState::Completed);
}
#[test]
fn stale_tmp_files_cleaned_on_open() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let tmp = q.config().jobs_dir().join("orphan.json.tmp");
    fs::write(&tmp, "{}").unwrap();
    drop(q);
    let _ = JobQueue::open(cfg(path)).unwrap();
    assert!(!tmp.exists());
}
#[test]
fn multiple_workers_shared_data_dir() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    for n in ["15", "21", "33", "35"] {
        q.submit(JobSpec::new(n)).unwrap();
    }
    let w1 = Worker::new(JobQueue::open(cfg(path.clone())).unwrap(), "w1");
    let w2 = Worker::new(JobQueue::open(cfg(path.clone())).unwrap(), "w2");
    let n1 = w1.run_once(2).unwrap();
    let n2 = w2.run_once(2).unwrap();
    assert_eq!(n1 + n2, 4);
    let list = JobQueue::open(cfg(path)).unwrap().list().unwrap();
    assert!(list.iter().all(|j| j.state == JobState::Completed));
}
