use std::process::{Command, Output};

fn psst(args: &[&str]) -> Output {
    let dir = std::env::temp_dir().join(format!("psst-init-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Command::new(env!("CARGO_BIN_EXE_psst-bin"))
        .args(args)
        .env_clear()
        .env("XDG_CONFIG_HOME", &dir)
        .env("HOME", &dir)
        // nothing listens here, so a request that reaches a backend fails fast
        .env("PSST_HOST", "http://127.0.0.1:1")
        .output()
        .unwrap()
}

#[test]
fn init_zsh_prints_the_zsh_function() {
    let out = psst(&["init", "zsh"]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        include_str!("../shell/psst.zsh")
    );
}

#[test]
fn init_bash_prints_the_bash_function() {
    let out = psst(&["init", "bash"]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        include_str!("../shell/psst.bash")
    );
}

#[test]
fn init_unknown_shell_fails_and_lists_supported() {
    let out = psst(&["init", "fish"]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains("zsh") && err.contains("bash"), "stderr: {err}");
}

#[test]
fn init_with_more_words_is_a_query_not_the_subcommand() {
    let out = psst(&["init", "a", "git", "repo"]);
    assert!(!out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    // reached the ollama backend (failed to connect), did not hit init handling
    assert!(err.contains("ollama"), "stderr: {err}");
}
