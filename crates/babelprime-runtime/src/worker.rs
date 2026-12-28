//! Autonomous worker: claim, execute via existing engine, verify, persist.

use crate::config::RuntimeConfig;
use crate::error::RuntimeError;
use crate::queue::JobQueue;
use crate::strategy::{recommend, scale_runtime_limits};
use crate::types::{now_ms, JobEventKind, JobId, JobRecord, JobState, VerificationRecord};
use babelprime_factor::{factorize_str, Completeness};
use babelprime_verify::verify_result;
use std::fs;
use std::time::{Duration, Instant};

pub struct Worker {
    queue: JobQueue,
    worker_id: String,
    cfg: RuntimeConfig,
}

impl Worker {
    pub fn new(queue: JobQueue, worker_id: impl Into<String>) -> Self {
        let cfg = queue.config().clone();
        Self {
            queue,
            worker_id: worker_id.into(),
            cfg,
        }
    }

    pub fn worker_id(&self) -> &str {
        &self.worker_id
    }

    pub fn queue(&self) -> &JobQueue {
        &self.queue
    }

    pub fn run_once(&self, max_jobs: usize) -> Result<usize, RuntimeError> {
        let _ = self.queue.recover_stale_claims();
        let mut done = 0usize;
        let start = Instant::now();
        loop {
            if max_jobs > 0 && done >= max_jobs {
                break;
            }
            if self.cfg.worker_max_runtime_ms > 0
                && start.elapsed().as_millis() as u64 >= self.cfg.worker_max_runtime_ms
            {
                break;
            }
            match self.queue.claim_next(&self.worker_id)? {
                Some(job) => {
                    let _ = self.execute_job(job);
                    done += 1;
                }
                None => break,
            }
        }
        Ok(done)
    }

    pub fn run_until<F>(&self, mut stop: F) -> Result<usize, RuntimeError>
    where
        F: FnMut() -> bool,
    {
        let mut total = 0usize;
        while !stop() {
            let n = self.run_once(self.cfg.max_concurrent_jobs)?;
            total += n;
            if n == 0 {
                std::thread::sleep(Duration::from_millis(self.cfg.poll_interval_ms.max(10)));
            }
        }
        Ok(total)
    }

    fn execute_job(&self, mut job: JobRecord) -> Result<JobRecord, RuntimeError> {
        if matches!(self.queue.load(&job.id)?.state, JobState::Cancelled) {
            self.queue.release_lock(&job.id)?;
            return Ok(job);
        }

        job.attempt_count = job.attempt_count.saturating_add(1);
        let attempt = job.attempt_count;
        self.queue
            .emit(&job, JobEventKind::AttemptStarted { attempt })?;

        let (mut cfg, decision) = if let Some(ref existing) = job.effective_config {
            let mut c = existing.clone();
            if attempt > 1 {
                scale_runtime_limits(
                    &mut c,
                    self.cfg.retry_budget_multiplier,
                    self.cfg.retry_timeout_multiplier,
                );
            }
            let d = job.strategy.clone().unwrap_or_else(|| {
                recommend(&parse_input(&job.spec.input), job.spec.profile, Some(&c)).1
            });
            (c, d)
        } else if let Some(ref ov) = job.spec.config_override {
            recommend(&parse_input(&job.spec.input), job.spec.profile, Some(ov))
        } else {
            recommend(&parse_input(&job.spec.input), job.spec.profile, None)
        };

        self.queue.emit(
            &job,
            JobEventKind::StrategySelected {
                reason: decision.reason.clone(),
                profile: format!("{:?}", decision.profile),
            },
        )?;

        let ckpt = self
            .cfg
            .checkpoints_dir()
            .join(format!("{}.ckpt", job.id.0));
        cfg.checkpoint_path = Some(ckpt.clone());
        if cfg.checkpoint_interval_ops == 0 {
            cfg.checkpoint_interval_ops = 50_000;
        }

        if ckpt.exists() {
            cfg.resume_path = Some(ckpt.clone());
            self.queue.emit(
                &job,
                JobEventKind::ResumeAttempt {
                    path: ckpt.display().to_string(),
                },
            )?;
        } else {
            cfg.resume_path = None;
        }

        job.strategy = Some(decision);
        job.effective_config = Some(cfg.clone());
        job.checkpoint_path = Some(ckpt.clone());
        job.updated_at_unix_ms = now_ms();
        self.queue.write_record_atomic(&job)?;

        let t0 = Instant::now();
        let factor_result = factorize_str(&job.spec.input, Some(cfg));
        let elapsed = t0.elapsed().as_millis() as u64;

        match factor_result {
            Ok(result) => {
                self.queue.emit(
                    &job,
                    JobEventKind::AttemptFinished {
                        attempt,
                        completeness: format!("{:?}", result.completeness).to_lowercase(),
                        elapsed_ms: elapsed,
                        operations: result.execution_metadata.operations_estimate,
                        budget_exhausted: result.execution_metadata.budget_exhausted,
                        timed_out: result.execution_metadata.timed_out,
                    },
                )?;
                if ckpt.exists() {
                    self.queue.emit(
                        &job,
                        JobEventKind::CheckpointWritten {
                            path: ckpt.display().to_string(),
                        },
                    )?;
                }

                let result_path = self.cfg.results_dir().join(format!("{}.json", job.id.0));
                fs::write(&result_path, serde_json::to_vec_pretty(&result)?)?;
                job.result_path = Some(result_path);
                job.result = Some(result.clone());

                match result.completeness {
                    Completeness::Complete => match verify_result(&result) {
                        Ok(()) => {
                            let ver = VerificationRecord {
                                passed: true,
                                message: "verify_result ok".into(),
                                checked_at_unix_ms: now_ms(),
                            };
                            self.queue.emit(
                                &job,
                                JobEventKind::Verification {
                                    passed: true,
                                    message: ver.message.clone(),
                                },
                            )?;
                            job.verification = Some(ver);
                            self.finish(&mut job, JobState::Completed, None)?;
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            let ver = VerificationRecord {
                                passed: false,
                                message: msg.clone(),
                                checked_at_unix_ms: now_ms(),
                            };
                            self.queue.emit(
                                &job,
                                JobEventKind::Verification {
                                    passed: false,
                                    message: msg.clone(),
                                },
                            )?;
                            job.verification = Some(ver);
                            self.finish(
                                &mut job,
                                JobState::Failed,
                                Some(format!("verification failed: {msg}")),
                            )?;
                        }
                    },
                    Completeness::Partial => {
                        job.verification = Some(VerificationRecord {
                            passed: false,
                            message: "partial result; not verified as complete".into(),
                            checked_at_unix_ms: now_ms(),
                        });
                        if job.attempt_count < job.spec.max_attempts {
                            self.schedule_retry(&mut job, "partial result")?;
                        } else {
                            self.finish(&mut job, JobState::Partial, Some("max attempts".into()))?;
                        }
                    }
                    Completeness::Incomplete => {
                        let reason = if result.execution_metadata.timed_out {
                            "timeout"
                        } else if result.execution_metadata.budget_exhausted {
                            "budget exhausted"
                        } else {
                            "incomplete"
                        };
                        if job.attempt_count < job.spec.max_attempts {
                            self.schedule_retry(&mut job, reason)?;
                        } else {
                            self.finish(
                                &mut job,
                                JobState::Interrupted,
                                Some(format!("{reason}; retry limit reached")),
                            )?;
                        }
                    }
                }
            }
            Err(e) => {
                let msg = e.to_string();
                self.queue.emit(
                    &job,
                    JobEventKind::Error {
                        message: msg.clone(),
                    },
                )?;
                let deterministic = msg.to_lowercase().contains("invalid");
                if deterministic || job.attempt_count >= job.spec.max_attempts {
                    self.finish(&mut job, JobState::Failed, Some(msg))?;
                } else {
                    self.schedule_retry(&mut job, &msg)?;
                }
            }
        }

        self.queue.release_lock(&job.id)?;
        self.queue.load(&job.id)
    }

    fn schedule_retry(&self, job: &mut JobRecord, reason: &str) -> Result<(), RuntimeError> {
        let from = format!("{:?}", job.state);
        job.state = JobState::Queued;
        job.last_error = Some(reason.to_string());
        job.worker_id = None;
        job.claimed_at_unix_ms = None;
        job.updated_at_unix_ms = now_ms();
        self.queue.write_record_atomic(job)?;
        self.queue.emit(
            job,
            JobEventKind::RetryScheduled {
                attempt: job.attempt_count,
                reason: reason.to_string(),
            },
        )?;
        self.queue.emit(
            job,
            JobEventKind::StateChanged {
                from,
                to: "queued".into(),
            },
        )?;
        Ok(())
    }

    fn finish(
        &self,
        job: &mut JobRecord,
        state: JobState,
        err: Option<String>,
    ) -> Result<(), RuntimeError> {
        let from = format!("{:?}", job.state);
        job.state = state;
        job.last_error = err;
        job.worker_id = None;
        job.claimed_at_unix_ms = None;
        job.updated_at_unix_ms = now_ms();
        self.queue.write_record_atomic(job)?;
        self.queue.emit(
            job,
            JobEventKind::StateChanged {
                from,
                to: format!("{state:?}").to_lowercase(),
            },
        )?;
        Ok(())
    }
}

fn parse_input(input: &str) -> num_bigint::BigUint {
    use num_traits::Num;
    let s = input.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        num_bigint::BigUint::from_str_radix(hex, 16).unwrap_or_default()
    } else {
        s.parse().unwrap_or_default()
    }
}

pub fn resume_job(queue: &JobQueue, id: &JobId) -> Result<JobRecord, RuntimeError> {
    let mut rec = queue.load(id)?;
    match rec.state {
        JobState::Interrupted | JobState::Paused | JobState::Partial => {
            let from = format!("{:?}", rec.state);
            rec.state = JobState::Queued;
            rec.updated_at_unix_ms = now_ms();
            queue.write_record_atomic(&rec)?;
            queue.emit(
                &rec,
                JobEventKind::StateChanged {
                    from,
                    to: "queued".into(),
                },
            )?;
            Ok(rec)
        }
        JobState::Queued => Ok(rec),
        other => Err(RuntimeError::InvalidTransition(format!(
            "cannot resume {other:?}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{JobSpec, StrategyProfile};
    use tempfile::tempdir;

    #[test]
    fn submit_and_complete_small() {
        let dir = tempdir().unwrap();
        let cfg = RuntimeConfig {
            data_dir: dir.path().to_path_buf(),
            max_concurrent_jobs: 1,
            poll_interval_ms: 10,
            ..Default::default()
        };
        let q = JobQueue::open(cfg).unwrap();
        let mut spec = JobSpec::new("143");
        spec.profile = StrategyProfile::Baseline;
        let rec = q.submit(spec).unwrap();
        let w = Worker::new(q, "test-worker");
        assert_eq!(w.run_once(1).unwrap(), 1);
        let done = w.queue().load(&rec.id).unwrap();
        assert_eq!(done.state, JobState::Completed);
        assert!(done.verification.as_ref().unwrap().passed);
    }
}
