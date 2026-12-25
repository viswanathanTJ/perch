use std::process::Command;

fn perchd() -> Command {
    Command::new(env!("CARGO_BIN_EXE_perchd"))
}

#[test]
fn unknown_arguments_print_usage() {
    for args in [&["--help"][..], &["--mock", "--purge"], &["x"]] {
        let out = perchd().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).starts_with("usage: perchd"));
    }
}

#[test]
fn version() {
    let out = perchd().arg("--version").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("perchd {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn purge_removes_only_perchs_own_folders() {
    let dir = std::env::temp_dir().join(format!("perchd-purge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for file in [
        "config/perch/config.toml",
        "config/other/keep",
        "state/perch/actions.log",
        "state/keep",
    ] {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }
    let purge = || {
        let mut command = perchd();
        command
            .arg("--purge")
            .env("HOME", &dir)
            .env("XDG_CONFIG_HOME", dir.join("config"));
        assert!(command
            .env("XDG_STATE_HOME", dir.join("state"))
            .status()
            .unwrap()
            .success());
    };
    purge();
    assert!(!dir.join("config/perch").exists() && !dir.join("state/perch").exists());
    assert!(dir.join("config/other/keep").exists() && dir.join("state/keep").exists());
    purge();
    std::fs::remove_dir_all(dir).unwrap();
}
