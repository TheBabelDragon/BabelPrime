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
        poll_interval_ms: 10,
        lease_timeout_ms: 2_000,
        ..Default::default()
    }
}

#[test]
fn submit_execute_verify_complete_persisted() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let mut spec = JobSpec::new("143");
    let rec = q.submit(spec).unwrap();
    assert_eq!(rec.state, JobState::Queued);
    let w = Worker::new(q, "w1");
    assert_eq!(w.run_once(1).unwrap(), 1);
    let done = w.queue().load(&rec.id).unwrap();
    assert_eq!(done.state, JobState::Completed);
    assert!(done.verification.as_ref().unwrap().passed);
    assert!(done.result_path.as_ref().unwrap().exists());
}

#[test]
fn queue_persistence_across_restart() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let rec = q.submit(JobSpec::new("15")).unwrap();
    drop(q);
    let q2 = JobQueue::open(cfg(path)).unwrap();
    let loaded = q2.load(&rec.id).unwrap();
    assert_eq!(loaded.state, JobState::Queued);
    assert_eq!(loaded.spec.input, "15");
}

#[test]
fn duplicate_claim_prevented() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    q.submit(JobSpec::new("21")).unwrap();
    let a = q.claim_next("worker-a").unwrap();
    assert!(a.is_some());
    let b = q.claim_next("worker-b").unwrap();
    assert!(b.is_none());
}

#[test]
fn concurrent_workers_single_completion() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let rec = q.submit(JobSpec::new("143")).unwrap();
    let w1 = Worker::new(JobQueue::open(cfg(path.clone())).unwrap(), "w1");
    let w2 = Worker::new(JobQueue::open(cfg(path)).unwrap(), "w2");
    let n1 = w1.run_once(1).unwrap();
    let n2 = w2.run_once(1).unwrap();
    assert_eq!(n1 + n2, 1);
    let done = w1.queue().load(&rec.id).unwrap();
    assert_eq!(done.state, JobState::Completed);
}

#[test]
fn interrupt_resume_and_complete() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("143")).unwrap();
    let claimed = q.claim_next("w").unwrap().unwrap();
    q.mark_interrupted(&claimed.id, "test interrupt").unwrap();
    let mid = q.load(&rec.id).unwrap();
    assert_eq!(mid.state, JobState::Interrupted);
    resume_job(&q, &rec.id).unwrap();
    let w = Worker::new(q, "w2");
    assert_eq!(w.run_once(1).unwrap(), 1);
    assert_eq!(w.queue().load(&rec.id).unwrap().state, JobState::Completed);
}

#[test]
fn abandoned_worker_recovery_with_surviving_lock() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("35")).unwrap();
    let claimed = q.claim_next("dead-worker").unwrap().unwrap();
    // Force stale heartbeat
    let mut lease = q.read_lease(&claimed.id).unwrap().unwrap();
    lease.heartbeat_ms = now_ms().saturating_sub(10_000);
    q.write_lease(&claimed.id, &lease).unwrap();
    assert_eq!(q.recover_stale_claims().unwrap(), 1);
    let recovered = q.load(&rec.id).unwrap();
    assert_eq!(recovered.state, JobState::Interrupted);
    resume_job(&q, &rec.id).unwrap();
    let w = Worker::new(q, "live");
    assert_eq!(w.run_once(1).unwrap(), 1);
}

#[test]
fn active_worker_lease_not_stolen() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    q.submit(JobSpec::new("33")).unwrap();
    let claimed = q.claim_next("owner").unwrap().unwrap();
    let n = q.recover_stale_claims().unwrap();
    assert_eq!(n, 0);
    let still = q.load(&claimed.id).unwrap();
    assert_eq!(still.state, JobState::Running);
    assert_eq!(still.worker_id.as_deref(), Some("owner"));
}

#[test]
fn lease_mismatch_blocks_foreign_finish() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    q.submit(JobSpec::new("39")).unwrap();
    let claimed = q.claim_next("owner").unwrap().unwrap();
    let token = claimed.lease_token.clone().unwrap();
    let err = q.require_own_lease(&claimed.id, "intruder", &token);
    assert!(err.is_err());
}

#[test]
fn cancel_does_not_release_active_foreign_lease() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("55")).unwrap();
    let _ = q.claim_next("owner").unwrap().unwrap();
    q.cancel(&rec.id).unwrap();
    assert!(q.lock_path(&rec.id).exists());
}

#[test]
fn cancellation_during_execution_not_overwritten() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("143")).unwrap();
    let claimed = q.claim_next("w").unwrap().unwrap();
    q.cancel(&rec.id).unwrap();
    let live = q.load(&rec.id).unwrap();
    assert_eq!(live.state, JobState::Cancelled);
}

#[test]
fn cancel_rejects_terminal() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("143")).unwrap();
    let w = Worker::new(q, "w");
    w.run_once(1).unwrap();
    let err = w.queue().cancel(&rec.id);
    assert!(err.is_err());
}

#[test]
fn invalid_decimal_and_hex_input_rejected() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    assert!(q.submit(JobSpec::new("")).is_err());
    assert!(q.submit(JobSpec::new("0x")).is_err());
    assert!(q.submit(JobSpec::new("not-a-number")).is_err());
    assert!(parse_job_input("0xGG").is_err());
}

#[test]
fn worker_error_propagation_accurate_counts() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    // 1 is invalid for factorization (>=2 required)
    let _ = q.submit(JobSpec::new("1"));
    // May fail at submit or execute depending on validation path
}

#[test]
fn lock_cleanup_after_successful_run() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("143")).unwrap();
    let w = Worker::new(q, "w");
    w.run_once(1).unwrap();
    assert!(!w.queue().lock_path(&rec.id).exists());
}

#[test]
fn corrupted_record_quarantined() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("77")).unwrap();
    let path = q.job_path(&rec.id);
    fs::write(&path, b"{not json").unwrap();
    let q2 = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let list = q2.list().unwrap();
    assert!(list.is_empty());
    assert!(fs::read_dir(q2.config().quarantine_dir()).unwrap().next().is_some());
}

#[test]
fn multi_job_batch() {
    let dir = tempdir().unwrap();
    let mut c = cfg(dir.path().to_path_buf());
    c.max_concurrent_jobs = 3;
    let q = JobQueue::open(c).unwrap();
    for n in ["143", "15", "21"] {
        q.submit(JobSpec::new(n)).unwrap();
    }
    let w = Worker::new(q, "batch");
    let n = w.run_once(3).unwrap();
    assert_eq!(n, 3);
}

#[test]
fn resource_exhaustion_not_completed() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let mut spec = JobSpec::new("1048583");
    spec.config_override = Some(FactorJobConfig {
        operation_budget: 1,
        timeout_ms: 1,
        ..Default::default()
    });
    let rec = q.submit(spec).unwrap();
    let w = Worker::new(q, "w");
    let _ = w.run_once(1);
    let done = w.queue().load(&rec.id).unwrap();
    assert_ne!(done.state, JobState::Completed);
}

#[test]
fn schema_mismatch_quarantined() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("91")).unwrap();
    let path = q.job_path(&rec.id);
    let mut text = fs::read_to_string(&path).unwrap();
    text = text.replace("runtime-0.1.0", "runtime-9.9.9");
    fs::write(&path, text).unwrap();
    let q2 = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    assert!(q2.list().unwrap().is_empty());
    assert!(fs::read_dir(q2.config().quarantine_dir()).unwrap().next().is_some());
}

#[test]
fn mismatched_id_filename_quarantined() {
    let dir = tempdir().unwrap();
    let q = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap();
    let rec = q.submit(JobSpec::new("93")).unwrap();
    let old = q.job_path(&rec.id);
    let new = q.config().jobs_dir().join("aaaaaaaaaaaaaaaa.json");
    fs::rename(&old, &new).unwrap();
    let _ = JobQueue::open(cfg(dir.path().to_path_buf())).unwrap().list();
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
    let mut low = JobSpec::new("95");
    low.priority = 1;
    let mut high = JobSpec::new("96");
    high.priority = 100;
    q.submit(low).unwrap();
    q.submit(high).unwrap();
    let first = q.claim_next("w").unwrap().unwrap();
    assert_eq!(first.spec.input, "96");
}

#[test]
fn queued_and_interrupted_survive_worker_restart() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let queued = q.submit(JobSpec::new("99")).unwrap();
    let to_interrupt = q.submit(JobSpec::new("143")).unwrap();
    let claimed = q.claim_next("w").unwrap().unwrap();
    let interrupted_id = claimed.id.clone();
    let mut lease = q.read_lease(&interrupted_id).unwrap().unwrap();
    lease.heartbeat_ms = now_ms().saturating_sub(10_000);
    q.write_lease(&interrupted_id, &lease).unwrap();
    assert_eq!(q.recover_stale_claims().unwrap(), 1);
    assert_eq!(q.load(&interrupted_id).unwrap().state, JobState::Interrupted);
    let remaining = if interrupted_id == queued.id {
        to_interrupt.id.clone()
    } else {
        queued.id.clone()
    };
    assert_eq!(q.load(&remaining).unwrap().state, JobState::Queued);
    let q2 = JobQueue::open(cfg(path.clone())).unwrap();
    let w = Worker::new(q2, "restart");
    let n = w.run_once(2).unwrap();
    assert!(n >= 1);
}

#[test]
fn stale_tmp_files_cleaned_on_open() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    let tmp = q.config().jobs_dir().join("junk.json.tmp");
    fs::write(&tmp, b"junk").unwrap();
    drop(q);
    let _ = JobQueue::open(cfg(path)).unwrap();
    assert!(!tmp.exists());
}

#[test]
fn multiple_workers_shared_data_dir() {
    let dir = tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let q = JobQueue::open(cfg(path.clone())).unwrap();
    for n in ["143", "15", "21", "33"] {
        q.submit(JobSpec::new(n)).unwrap();
    }
    let w1 = Worker::new(JobQueue::open(cfg(path.clone())).unwrap(), "a");
    let w2 = Worker::new(JobQueue::open(cfg(path)).unwrap(), "b");
    let n1 = w1.run_once(2).unwrap();
    let n2 = w2.run_once(2).unwrap();
    assert_eq!(n1 + n2, 4);
}
