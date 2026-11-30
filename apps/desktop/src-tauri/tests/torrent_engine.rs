//! Torrents through the aria2 engine, against a swarm on this machine.

mod support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mbiro_desktop::engine::aria2::{Aria2Engine, Aria2Options};
use mbiro_desktop::engine::{AddRequest, BrowserContext, Engine, JobState, JobStatus};
use support::swarm::{self, Torrent};

const NAME: &str = "site-photos.bin";
const SIZE: usize = 6 * 1024 * 1024;

fn aria2_binary() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/aria2c-universal-apple-darwin");
    assert!(
        path.exists(),
        "aria2c is missing: run scripts/build-aria2.sh first"
    );
    path
}

/// A fresh, empty folder for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mbiro-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch folder");
    dir
}

async fn wait_for(
    engine: &Aria2Engine,
    id: &str,
    what: &str,
    done: impl Fn(&JobStatus) -> bool,
) -> JobStatus {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let status = engine.status(id).await.expect("status");
        assert_ne!(
            status.state,
            JobState::Failed,
            "download failed: {:?}",
            status.error
        );
        if done(&status) {
            return status;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn magnet_request(magnet: &str, dir: &Path) -> AddRequest {
    AddRequest {
        url: magnet.parse().expect("magnet link"),
        dir: dir.to_owned(),
        connections: 8,
        filename: None,
        context: BrowserContext::default(),
        video: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_link_downloads_pauses_and_resumes_after_a_relaunch() {
    let root = scratch("torrent-magnet");
    let (seed_dir, save_dir) = (root.join("seed"), root.join("save"));
    std::fs::create_dir_all(&seed_dir).unwrap();

    let body = support::pattern(SIZE);
    std::fs::write(seed_dir.join(NAME), &body).unwrap();

    let seeder_port = swarm::free_port();
    let tracker = swarm::start_tracker(seeder_port).await;
    let torrent = Torrent::of(NAME, &body, tracker);
    let torrent_file = root.join("seed.torrent");
    std::fs::write(&torrent_file, &torrent.file).unwrap();
    // Slow enough that the download can be stopped part of the way through.
    let _seeder = swarm::start_seeder(&aria2_binary(), &seed_dir, &torrent_file, seeder_port, "1M");

    // DHT off: the only peer is the one the local tracker names.
    let engine = Aria2Engine::start_with(
        &aria2_binary(),
        &root.join("run"),
        Aria2Options { dht: false },
    )
    .await
    .expect("start engine");
    let magnet = torrent.magnet(tracker);

    // The link alone is enough: the description arrives from the peer, and the
    // files follow under the same id.
    let id = engine
        .add(magnet_request(&magnet, &save_dir))
        .await
        .expect("add magnet");
    let started = wait_for(&engine, &id, "the first bytes", |s| {
        s.total_bytes == SIZE as u64 && s.completed_bytes > 0
    })
    .await;
    assert_eq!(started.id, id);
    assert_eq!(started.name, NAME);

    engine.pause(&id).await.expect("pause");
    let paused = wait_for(&engine, &id, "pause", |s| s.state == JobState::Paused).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    let still = engine.status(&id).await.expect("status");
    assert_eq!(still.completed_bytes, paused.completed_bytes);
    engine.resume(&id).await.expect("resume");

    // Quit part of the way through, as closing the app does.
    let before = wait_for(&engine, &id, "a third of the file", |s| {
        s.completed_bytes > SIZE as u64 / 3
    })
    .await;
    assert!(before.completed_bytes < SIZE as u64);
    engine.shutdown().await;

    // Relaunch. aria2 has forgotten the download, so it is added again.
    assert!(engine.restart_if_dead().await.expect("restart"));
    let id = engine
        .add(magnet_request(&magnet, &save_dir))
        .await
        .expect("add magnet again");
    let resumed = wait_for(&engine, &id, "the download to come back", |s| {
        s.total_bytes == SIZE as u64
    })
    .await;
    assert!(
        resumed.completed_bytes >= SIZE as u64 / 4,
        "started over: {} bytes kept of {} before quitting",
        resumed.completed_bytes,
        before.completed_bytes
    );

    wait_for(&engine, &id, "completion", |s| s.state == JobState::Done).await;
    assert_eq!(std::fs::read(save_dir.join(NAME)).unwrap(), body);

    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&root);
}
