//! File priorities, wanted files and sequential mode, wired to a real multi-file torrent.

use std::collections::HashSet;
use std::time::Duration;

use torrent_engine::adapter::{Engine, EngineConfig};
use torrent_engine::policy::{FilePriority, MseMode, file_levels, wanted_files};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn priorities_wanted_files_and_sequential_round_trip() {
    let root = std::env::temp_dir().join(format!("alirin-priorities-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let pack = root.join("pack");
    std::fs::create_dir_all(&pack).expect("pack dir");
    std::fs::write(pack.join("a.bin"), vec![1u8; 64 * 1024]).expect("a");
    std::fs::write(pack.join("b.bin"), vec![2u8; 64 * 1024]).expect("b");

    let created = librqbit::create_torrent(
        &pack,
        librqbit::CreateTorrentOptions {
            name: Some("pack"),
            trackers: Vec::new(),
            piece_length: Some(16 * 1024),
        },
        &librqbit::spawn_utils::BlockingSpawner::new(1),
    )
    .await
    .expect("create torrent");
    let torrent = created.as_bytes().expect("serialize").to_vec();

    let engine = Engine::start(EngineConfig {
        output_dir: root.clone(),
        mse: MseMode::Enabled,
        listen: None,
        dht: false,
        lsd: false,
        upnp: false,
        utp: false,
        pex: true,
        webseed_enabled: true,
        proxy: None,
        stream: None,
    })
    .await
    .expect("start engine");
    let hash = engine
        .add_existing_torrent_bytes(torrent, Vec::new(), true)
        .await
        .expect("add paused");

    // a.bin: high priority and wanted. b.bin: skipped.
    let priorities = [FilePriority::High, FilePriority::Skip];
    engine
        .set_file_priorities(&hash, file_levels(&priorities))
        .expect("set priorities");
    assert_eq!(engine.file_priorities(&hash).expect("read"), vec![2, 0]);

    let wanted: HashSet<usize> = wanted_files(&priorities);
    engine
        .set_wanted_files(&hash, &wanted)
        .await
        .expect("set wanted");
    assert_eq!(engine.only_files(&hash).expect("only files"), Some(vec![0]));

    // Both directions are checked; the engine's default order is not asserted here.
    engine.set_sequential(&hash, true).expect("sequential on");
    assert!(engine.is_sequential(&hash).expect("read on"));
    engine.set_sequential(&hash, false).expect("sequential off");
    assert!(!engine.is_sequential(&hash).expect("read off"));

    // A torrent that is paused stays paused through these settings.
    assert!(engine.is_paused(&hash).expect("paused"));
    tokio::time::sleep(Duration::from_millis(50)).await;

    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&root);
}
