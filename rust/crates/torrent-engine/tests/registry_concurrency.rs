//! Concurrent-add test for the registry (BAB 7.2 invariant 2; mitigation for rqbit #711).
//! Many threads race to register the same info hash: exactly one must win.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use torrent_engine::registry::Registry;

#[test]
fn exactly_one_of_many_concurrent_adds_wins() {
    let reg = Arc::new(Registry::new());
    let wins = Arc::new(AtomicUsize::new(0));
    let hash = "8a1f0e5c2b7d9a4e6f3c1b0a9d8e7f6a5b4c3d2e";
    let mut joins = Vec::new();
    for i in 0..64u64 {
        let reg = Arc::clone(&reg);
        let wins = Arc::clone(&wins);
        joins.push(thread::spawn(move || {
            if reg.register(hash, i + 1).is_ok() {
                wins.fetch_add(1, Ordering::SeqCst);
            }
        }));
    }
    for j in joins {
        j.join().expect("thread panicked");
    }
    assert_eq!(wins.load(Ordering::SeqCst), 1);
    assert_eq!(reg.len(), 1);
    assert!(reg.id_for(hash).unwrap().is_some());
}

#[test]
fn distinct_hashes_all_register() {
    let reg = Arc::new(Registry::new());
    let mut joins = Vec::new();
    for i in 0..32u64 {
        let reg = Arc::clone(&reg);
        joins.push(thread::spawn(move || {
            reg.register(&format!("{i:040x}"), i).is_ok()
        }));
    }
    let ok = joins
        .into_iter()
        .map(|j| j.join().unwrap())
        .filter(|b| *b)
        .count();
    assert_eq!(ok, 32);
    assert_eq!(reg.len(), 32);
}

#[test]
fn release_allows_reregistration() {
    let reg = Registry::new();
    let h = "aa".repeat(20);
    reg.register(&h, 1).unwrap();
    assert!(reg.register(&h, 2).is_err());
    reg.release(&h).unwrap();
    assert!(reg.register(&h, 2).is_ok());
    assert_eq!(reg.id_for(&h).unwrap(), Some(2));
}
