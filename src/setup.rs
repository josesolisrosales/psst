//! `psst --setup`: detect what's available, recommend one, let the user pick another,
//! save the choice to the config file, and run a smoke test.
//! No secrets are stored: API keys must come from environment variables.

use serde_json::Value;
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
    process::Command,
    time::Duration,
};

pub fn config_path() -> PathBuf {
    let base = env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config")
        });
    base.join("psst").join("config")
}

/// Look up `key` (e.g. "backend") in the config file.
pub fn config_get(key: &str) -> Option<String> {
    parse_config(&fs::read_to_string(config_path()).ok()?, key)
}

/// Find `key` in `key=value` text. Whitespace around keys and values is ignored;
/// lines without `=` (including blanks and `#` comments) are skipped; empty values count as unset.
fn parse_config(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// True if an rc file's active (non-comment) lines load the psst shell function.
pub fn rc_has_integration(rc_text: &str) -> bool {
    rc_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .any(|l| l.contains("psst-bin init") || l.contains("psst.zsh") || l.contains("psst.bash"))
}

/// What to tell the user about shell integration, given `$SHELL` and the rc file's text.
/// Never edits anything; it only returns the line for the user to add.
fn hint_for(shell_path: &str, rc_text: Option<&str>) -> String {
    let shell = shell_path.rsplit('/').next().unwrap_or("");
    let rc = match shell {
        "zsh" => "~/.zshrc",
        "bash" => "~/.bashrc",
        _ => return "Shell integration supports zsh and bash only; see the README.".into(),
    };
    if rc_text.is_some_and(rc_has_integration) {
        return format!("Shell integration already appears in {rc}.");
    }
    format!("To preload commands at your prompt, add this line to {rc} and restart your shell:\n\n  eval \"$(psst-bin init {shell})\"")
}

fn integration_hint() -> String {
    let shell = env::var("SHELL").unwrap_or_default();
    let home = env::var("HOME").unwrap_or_default();
    let rc_name = if shell.ends_with("bash") {
        ".bashrc"
    } else {
        ".zshrc"
    };
    let text = fs::read_to_string(PathBuf::from(home).join(rc_name)).ok();
    hint_for(&shell, text.as_deref())
}

struct Option_ {
    id: &'static str,
    label: &'static str,
    ok: bool,
    detail: String,
    model: String,
    howto: &'static str,
}

fn ask(prompt: &str) -> String {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut s = String::new();
    let _ = io::stdin().read_line(&mut s);
    s.trim().to_string()
}

fn on_path(bin: &str, arg: &str) -> bool {
    Command::new(bin)
        .arg(arg)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn detect_ollama() -> (Option_, Vec<String>) {
    let host = crate::setting("host").unwrap_or_else(|| "http://localhost:11434".into());
    let resp = ureq::get(&format!("{host}/api/tags"))
        .timeout(Duration::from_secs(2))
        .call();
    let mut models = Vec::new();
    let (ok, detail, model);
    match resp.ok().and_then(|r| r.into_json::<Value>().ok()) {
        Some(v) => {
            models = v["models"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|m| m["name"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let best = models
                .iter()
                .find(|m| m.contains("coder"))
                .or(models.first())
                .cloned();
            match best {
                Some(b) => {
                    ok = true;
                    detail = format!("running at {host}; models: {}", models.join(", "));
                    model = b;
                }
                None => {
                    ok = false;
                    detail = format!("running at {host} but no models pulled");
                    model = "qwen2.5-coder:3b".into();
                }
            }
        }
        None => {
            ok = false;
            detail = if on_path("ollama", "--version") {
                "installed but server not running (`ollama serve`)".into()
            } else {
                "not detected".into()
            };
            model = "qwen2.5-coder:3b".into();
        }
    }
    (Option_ { id: "ollama", label: "Ollama (local, private, free)", ok, detail, model,
        howto: "Install from https://ollama.com, run `ollama serve`, then `ollama pull qwen2.5-coder:3b`." }, models)
}

fn detect_bedrock() -> Option_ {
    let model = env::var("ANTHROPIC_DEFAULT_HAIKU_MODEL")
        .unwrap_or_else(|_| "global.anthropic.claude-haiku-4-5-20251001-v1:0".into());
    let (ok, detail) = if env::var("AWS_BEARER_TOKEN_BEDROCK").is_ok() {
        (true, "AWS_BEARER_TOKEN_BEDROCK is set".to_string())
    } else if on_path("aws", "--version") {
        let who = Command::new("aws")
            .args(["sts", "get-caller-identity", "--output", "json"])
            .output();
        match who {
            Ok(o) if o.status.success() => {
                let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
                (
                    true,
                    format!(
                        "AWS credentials valid ({})",
                        v["Arn"].as_str().unwrap_or("unknown identity")
                    ),
                )
            }
            _ => (
                false,
                "aws CLI found but no valid session (try `aws sso login`)".into(),
            ),
        }
    } else {
        (false, "no aws CLI and no AWS_BEARER_TOKEN_BEDROCK".into())
    };
    Option_ { id: "bedrock", label: "Amazon Bedrock (your AWS IAM)", ok, detail, model,
        howto: "Install AWS CLI v2 and sign in (`aws sso login`), set AWS_PROFILE and AWS_REGION; or export AWS_BEARER_TOKEN_BEDROCK." }
}

fn detect_claude_code() -> Option_ {
    let bin = env::var("PSST_CLAUDE_BIN").unwrap_or_else(|_| "claude".into());
    let ok = on_path(&bin, "--version");
    Option_ {
        id: "claude-code",
        label: "Claude Code (reuses its login; slower startup)",
        ok,
        detail: if ok {
            format!("`{bin}` found")
        } else {
            "`claude` not found".into()
        },
        model: "haiku".into(),
        howto: "Install Claude Code and sign in; then re-run `psst --setup`.",
    }
}

fn detect_key(
    id: &'static str,
    label: &'static str,
    var: &str,
    model: &str,
    howto: &'static str,
) -> Option_ {
    let ok = env::var(var).is_ok();
    Option_ {
        id,
        label,
        ok,
        detail: if ok {
            format!("{var} is set")
        } else {
            format!("{var} not set")
        },
        model: model.into(),
        howto,
    }
}

pub fn run() {
    println!("psst setup: scanning what's available...\n");
    let (ollama, models) = detect_ollama();
    let mut opts = vec![
        ollama,
        detect_bedrock(),
        detect_claude_code(),
        detect_key("anthropic", "Anthropic API", "ANTHROPIC_API_KEY", "claude-haiku-4-5",
            "Create a key at https://console.anthropic.com and add `export ANTHROPIC_API_KEY=...` to your shell profile."),
        detect_key("openai", "OpenAI API", "OPENAI_API_KEY", "gpt-4o-mini",
            "Add `export OPENAI_API_KEY=...` to your shell profile (set PSST_OPENAI_BASE for compatible servers)."),
    ];
    // Recommendation order favors local/private, then your existing cloud identity.
    let rec = opts.iter().position(|o| o.ok);

    for (i, o) in opts.iter().enumerate() {
        let mark = if o.ok { "ok " } else { "-- " };
        let star = if Some(i) == rec {
            "  <- recommended"
        } else {
            ""
        };
        println!(
            "  {}) [{mark}] {}{star}\n        {}",
            i + 1,
            o.label,
            o.detail
        );
    }
    println!();
    let default = rec.map(|r| (r + 1).to_string()).unwrap_or_default();
    let prompt = if rec.is_some() {
        format!("Choose 1-{} [Enter = {default}]: ", opts.len())
    } else {
        format!(
            "Nothing is ready yet. Choose 1-{} to see setup steps: ",
            opts.len()
        )
    };
    let mut choice = ask(&prompt);
    if choice.is_empty() {
        choice = default;
    }
    let idx = match choice.parse::<usize>() {
        Ok(n) if (1..=opts.len()).contains(&n) => n - 1,
        _ => {
            eprintln!("psst: invalid choice");
            std::process::exit(1);
        }
    };
    let chosen = opts.remove(idx);

    if !chosen.ok {
        println!("\n{} isn't ready yet.\n  {}\n", chosen.label, chosen.howto);
        if ask("Save this choice anyway and finish setup later? [y/N]: ").to_lowercase() != "y" {
            println!("Nothing saved. Re-run `psst --setup` when ready.");
            return;
        }
    }

    // Model selection (accept default, or type another).
    let mut model = chosen.model.clone();
    if chosen.id == "ollama" && models.len() > 1 {
        println!("\nInstalled models: {}", models.join(", "));
    }
    let m = ask(&format!("\nModel [Enter = {model}]: "));
    if !m.is_empty() {
        model = m;
    }

    // Offer to pull an Ollama model that isn't present yet.
    if chosen.id == "ollama"
        && chosen.ok
        && !models
            .iter()
            .any(|x| *x == model || x.starts_with(&format!("{model}:")))
        && ask(&format!("`{model}` isn't pulled. Pull it now? [Y/n]: ")).to_lowercase() != "n"
    {
        let _ = Command::new("ollama").args(["pull", &model]).status();
    }

    let path = config_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Err(e) = fs::write(&path, format!("backend={}\nmodel={model}\n", chosen.id)) {
        eprintln!("psst: could not write {}: {e}", path.display());
        std::process::exit(1);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    println!(
        "\nSaved to {} (env vars PSST_BACKEND / PSST_MODEL still override).",
        path.display()
    );

    // Smoke test.
    if chosen.ok {
        println!("Testing: \"list files in the current directory\" ...");
        let sys = crate::system_prompt();
        match crate::run(
            chosen.id,
            "list files in the current directory",
            &sys,
            Some(model),
        ) {
            Ok(raw) => println!(
                "  -> {}\n\nAll set. Try: psst \"command to list all iam users in an aws account\"",
                crate::clean(&raw)
            ),
            Err(e) => println!("  test failed: {e}\nRe-run `psst --setup` to pick another option."),
        }
    }

    println!("\n{}", integration_hint());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_config_reads_trimmed_values() {
        let text = "backend = openai\nmodel=gpt-4o-mini\n";
        assert_eq!(parse_config(text, "backend").as_deref(), Some("openai"));
        assert_eq!(parse_config(text, "model").as_deref(), Some("gpt-4o-mini"));
    }

    #[test]
    fn parse_config_skips_comments_blanks_and_missing_or_empty_keys() {
        let text = "# backend=ollama\n\nmodel=\nnoequals\nbackend=bedrock\n";
        assert_eq!(parse_config(text, "backend").as_deref(), Some("bedrock"));
        assert_eq!(parse_config(text, "model"), None);
        assert_eq!(parse_config(text, "host"), None);
        assert_eq!(parse_config("", "backend"), None);
    }

    #[test]
    fn parse_config_keeps_equals_signs_inside_values() {
        assert_eq!(
            parse_config("host=http://x/?a=b", "host").as_deref(),
            Some("http://x/?a=b")
        );
    }

    #[test]
    fn rc_detects_active_integration_lines() {
        assert!(rc_has_integration(
            "export A=1\neval \"$(psst-bin init zsh)\"\n"
        ));
        assert!(rc_has_integration("source ~/psst/shell/psst.zsh"));
        assert!(!rc_has_integration(
            "# eval \"$(psst-bin init zsh)\"\nexport A=1\n"
        ));
        assert!(!rc_has_integration(""));
    }

    #[test]
    fn hint_prints_exact_line_when_missing() {
        let h = hint_for("/bin/zsh", Some("export A=1\n"));
        assert!(h.contains("~/.zshrc"));
        assert!(h.contains("eval \"$(psst-bin init zsh)\""));
        assert!(hint_for("/bin/zsh", None).contains("eval \"$(psst-bin init zsh)\""));
        assert!(hint_for("/usr/bin/bash", None).contains("psst-bin init bash"));
    }

    #[test]
    fn hint_reports_already_installed_and_unknown_shells() {
        let h = hint_for("/bin/zsh", Some("eval \"$(psst-bin init zsh)\""));
        assert!(h.contains("already"));
        assert!(hint_for("/usr/bin/fish", None).contains("zsh and bash"));
    }
}
