//! A torrent through the job manager, against a swarm on this machine: the
//! queue, pausing, and quitting and relaunching.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mbiro_desktop::engine::aria2::{Aria2Engine, Aria2Options};
use mbiro_desktop::engine::{BrowserContext, JobState};
use mbiro_desktop::jobs::{Config, JobView, Kind, Manager, NewJob};
use support::swarm::{self, Torrent};

const NAME: &str = "site-photos.bin";
const SIZE: u64 = 6 * 1024 * 1024;

fn aria2_binary() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/aria2c-universal-apple-darwin");
    assert!(
        path.exists(),
        "aria2c is missing: run scripts/build-aria2.sh first"
    );
    path
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mbiro-jobs-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch folder");
    dir
}

/// An engine that finds peers only through the torrent's own tracker.
async fn engine(dir: &Path) -> Arc<Aria2Engine> {
    Arc::new(
        Aria2Engine::start_with(
            &aria2_binary(),
            &dir.join("run"),
            Aria2Options { dht: false },
        )
        .await
        .expect("start aria2"),
    )
}

fn manager(dir: &Path, engine: Arc<Aria2Engine>) -> Manager {
    let config = Config {
        db_path: dir.join("jobs.sqlite"),
        default_dir: dir.join("downloads"),
        max_concurrent: 3,
        retry_delay: Duration::from_millis(300),
    };
    Manager::open(config, Some(engine), None).expect("open the job list")
}

async fn run_until(manager: &Manager, what: &str, done: impl Fn(&JobView) -> bool) -> JobView {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        manager.tick().await.expect("tick");
        let job = manager.snapshot().expect("snapshot").remove(0);
        assert_ne!(job.state, JobState::Failed, "failed: {:?}", job.error);
        if done(&job) {
            return job;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: {job:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_runs_in_the_queue_and_resumes_after_quit_and_relaunch() {
    let dir = scratch("torrent");
    let seed_dir = dir.join("seed");
    std::fs::create_dir_all(&seed_dir).unwrap();
    let body = support::pattern(SIZE as usize);
    std::fs::write(seed_dir.join(NAME), &body).unwrap();

    let seeder_port = swarm::free_port();
    let tracker = swarm::start_tracker(seeder_port).await;
    let torrent = Torrent::of(NAME, &body, tracker);
    let torrent_file = dir.join("seed.torrent");
    std::fs::write(&torrent_file, &torrent.file).unwrap();
    let _seeder = swarm::start_seeder(&aria2_binary(), &seed_dir, &torrent_file, seeder_port, "1M");

    // First run. The list shows the given title until the torrent's own name arrives.
    let first_engine = engine(&dir).await;
    let first = manager(&dir, first_engine.clone());
    let id = first
        .add(NewJob {
            kind: Kind::Torrent,
            url: torrent.magnet(tracker).parse().unwrap(),
            dir: None,
            filename: None,
            connections: None,
            context: BrowserContext::default(),
            video: None,
            title: Some("Torrent".into()),
        })
        .unwrap();
    let queued = first.snapshot().unwrap().remove(0);
    assert_eq!(
        (queued.kind, queued.name.as_str()),
        (Kind::Torrent, "Torrent")
    );

    let started = run_until(&first, "the first bytes", |job| {
        job.total_bytes == SIZE && job.completed_bytes > 0
    })
    .await;
    assert_eq!(started.name, NAME);
    assert!(started.connections >= 1, "the peer is counted");
    assert!(!started.resume_doubtful);

    // Pause holds it still; resume puts it back in the queue.
    first.pause(id).await.unwrap();
    let paused = first.snapshot().unwrap().remove(0);
    assert_eq!(paused.state, JobState::Paused);
    tokio::time::sleep(Duration::from_millis(600)).await;
    first.tick().await.unwrap();
    assert_eq!(
        first.snapshot().unwrap()[0].completed_bytes,
        paused.completed_bytes
    );
    first.resume(id).unwrap();

    // Quit a third of the way through.
    run_until(&first, "a third of the file", |job| {
        job.completed_bytes > SIZE / 3
    })
    .await;
    first_engine.shutdown().await;
    drop(first);

    // Second run: a new aria2 and a new manager on the same job list.
    let second_engine = engine(&dir).await;
    let second = manager(&dir, second_engine.clone());
    let restored = second.snapshot().unwrap().remove(0);
    assert_eq!(restored.state, JobState::Queued);
    assert_eq!(restored.name, NAME);
    let back = run_until(&second, "the torrent to come back", |job| {
        job.state == JobState::Active && job.total_bytes == SIZE
    })
    .await;
    assert!(
        back.completed_bytes >= SIZE / 4,
        "started over: only {} bytes kept",
        back.completed_bytes
    );

    let done = run_until(&second, "completion", |job| job.state == JobState::Done).await;
    assert_eq!(done.completed_bytes, SIZE);
    assert_eq!(std::fs::read(done.path()).unwrap(), body);

    second_engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
