use babelprime_runtime::{JobQueue, JobSpec, RuntimeConfig, StrategyProfile, Worker};
use criterion::{criterion_group, criterion_main, Criterion};
use std::time::Duration;
use tempfile::tempdir;

fn run_input(input: &str) {
    let dir = tempdir().unwrap();
    let cfg = RuntimeConfig {
        data_dir: dir.path().to_path_buf(),
        max_concurrent_jobs: 1,
        poll_interval_ms: 1,
        lease_timeout_ms: 5_000,
        ..Default::default()
    };
    let q = JobQueue::open(cfg).unwrap();
    let mut spec = JobSpec::new(input);
    spec.profile = StrategyProfile::Baseline;
    q.submit(spec).unwrap();
    Worker::new(q, "bench").run_once(1).unwrap();
}

fn bench_jobs(c: &mut Criterion) {
    let mut g = c.benchmark_group("runtime_jobs");
    g.sample_size(10);
    g.measurement_time(Duration::from_secs(8));
    g.bench_function("small_143", |b| b.iter(|| run_input("143")));
    g.finish();
}

criterion_group!(benches, bench_jobs);
criterion_main!(benches);
