//! Rolling log file: rotation, the file count, and redaction on write.

use std::path::PathBuf;

use torrent_diag::RollingLog;

fn fresh_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alirin-rolling-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn rotates_and_keeps_only_the_newest_files() {
    let dir = fresh_dir("rotate");
    let path = dir.join("alirin.log");
    let log = RollingLog::new(path.clone(), 1024, 2);
    for i in 0..200 {
        let line = format!("line {i:03} padding padding padding padding padding padding padding");
        log.write_line(&line, true).unwrap();
    }
    assert!(path.exists());
    assert!(dir.join("alirin.log.1").exists());
    assert!(dir.join("alirin.log.2").exists());
    assert!(!dir.join("alirin.log.3").exists());
    for file in [
        path.clone(),
        dir.join("alirin.log.1"),
        dir.join("alirin.log.2"),
    ] {
        let len = std::fs::metadata(&file).unwrap().len();
        assert!(len <= 1024, "{} is {len} bytes", file.display());
    }
    let newest = std::fs::read_to_string(&path).unwrap();
    assert!(newest.contains("line 199"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lines_are_redacted_before_they_are_written() {
    let dir = fresh_dir("redact");
    let path = dir.join("alirin.log");
    let log = RollingLog::new(path.clone(), 64 * 1024, 1);
    log.write_line("Cookie: sid=abc", true).unwrap();
    log.write_line("fetch http://user:hunter2@t.example/a", true)
        .unwrap();
    log.write_line("peer 10.1.2.3 and 2001:db8:1:2::5", true)
        .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("sid=abc"));
    assert!(!text.contains("hunter2"));
    assert!(!text.contains("10.1.2.3"));
    assert!(text.contains("10.1.*.*"));
    assert!(text.contains("2001:db8::*"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_zero_keep_still_keeps_one_rotated_file() {
    let dir = fresh_dir("keep-zero");
    let path = dir.join("alirin.log");
    let log = RollingLog::new(path.clone(), 1024, 0);
    for i in 0..100 {
        let line = format!("entry {i:03} padding padding padding padding padding padding padding");
        log.write_line(&line, false).unwrap();
    }
    assert!(dir.join("alirin.log.1").exists());
    assert!(!dir.join("alirin.log.2").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
