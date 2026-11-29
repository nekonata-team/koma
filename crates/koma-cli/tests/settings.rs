#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::process::Command;

#[test]
fn settings_follows_links_and_reports_read_only_targets() {
    let root = std::env::temp_dir().join(format!("koma-settings-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let target = root.join("source.toml");
    let link = root.join("config.toml");
    fs::write(&target, "").unwrap();
    symlink(&target, &link).unwrap();

    let mut settings = Command::new(env!("CARGO_BIN_EXE_koma"));
    settings
        .arg("settings")
        .env("KOMA_CONFIG", &link)
        .env("VISUAL", "true");
    assert!(settings.status().unwrap().success());
    fs::set_permissions(&target, fs::Permissions::from_mode(0o444)).unwrap();
    let output = settings.output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("read-only"));
    assert!(settings.arg("--path").status().unwrap().success());
    fs::remove_dir_all(root).unwrap();
}
