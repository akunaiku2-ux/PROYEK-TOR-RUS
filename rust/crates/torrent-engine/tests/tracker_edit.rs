//! Tracker editing by remove and re-add (the fork fixes trackers at add time). The info hash must
//! stay the same and a paused torrent must stay paused.

use torrent_engine::adapter::{Engine, EngineConfig};
use torrent_engine::policy::MseMode;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replace_trackers_keeps_hash_and_paused_state() {
    let root = std::env::temp_dir().join(format!("alirin-trackers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("root");
    let src = root.join("payload.bin");
    std::fs::write(&src, vec![7u8; 64 * 1024]).expect("write");

    let created = librqbit::create_torrent(
        &src,
        librqbit::CreateTorrentOptions {
            name: Some("payload.bin"),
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
    .expect("start");
    let hash = engine
        .add_existing_torrent_bytes(torrent, Vec::new(), true)
        .await
        .expect("add paused");

    let new_hash = engine
        .replace_trackers(&hash, vec!["http://127.0.0.1:9/announce".to_owned()])
        .await
        .expect("replace trackers");
    assert_eq!(new_hash, hash, "info hash must not change");
    assert!(engine.is_paused(&new_hash).expect("paused flag"));
    engine.progress(&new_hash).expect("torrent is registered");

    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&root);
}
