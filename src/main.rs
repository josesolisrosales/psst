//! psst-bin: turn a natural-language request into one shell command.
//! Prints ONLY the command to stdout (status/errors go to stderr) so the
//! shell wrapper can capture it and preload it into the next prompt.
//!
//! Backends (PSST_BACKEND): ollama (default) | bedrock | anthropic | openai | claude-code | auto
//! auto = try ollama, bedrock, anthropic (if key), openai (if key), then claude-code.

mod setup;

use serde_json::{json, Value};
use std::{
    env,
    io::IsTerminal,
    process::{exit, Command},
    time::Duration,
};

const SYSTEM: &str = "You convert a request into exactly ONE shell command.\n\
Rules:\n\
- Output the command only. No explanation, no markdown, no backticks, no comments.\n\
- One line. Use pipes or && if needed.\n\
- Prefer read-only commands unless the request clearly asks to change something.\n\
- Never invent flags. If unsure, use the simplest well-known form.\n\
- Target shell: {SHELL}. OS: {OS}.";

const SHOTS: &[(&str, &str)] = &[
    ("list all iam users in an aws account", "aws iam list-users"),
    (
        "find files larger than 100MB under current dir",
        "find . -type f -size +100M",
    ),
    ("show listening tcp ports", "lsof -iTCP -sTCP:LISTEN -n -P"),
    (
        "undo last git commit but keep changes",
        "git reset --soft HEAD~1",
    ),
    ("list running docker containers", "docker ps"),
];

/// Resolve a setting: env PSST_<NAME> wins, then ~/.config/psst/config.
fn setting(name: &str) -> Option<String> {
    env::var(format!("PSST_{}", name.to_uppercase()))
        .ok()
        .or_else(|| setup::config_get(name))
}

fn system_prompt() -> String {
    let shell = env::var("SHELL").unwrap_or_else(|_| "zsh".into());
    SYSTEM
        .replace("{SHELL}", &shell)
        .replace("{OS}", env::consts::OS)
}

fn clean(raw: &str) -> String {
    // A fence line is "```" optionally followed by a language tag; only that exact
    // tag is dropped, so commands that merely start with "sh"/"bash" survive.
    let line = raw
        .lines()
        .map(str::trim)
        .map(|l| match l.strip_prefix("```") {
            Some(rest) if matches!(rest.trim(), "" | "bash" | "sh" | "zsh" | "shell") => "",
            Some(rest) => rest,
            None => l,
        })
        .find(|l| !l.is_empty())
        .unwrap_or("");
    line.trim_matches('`')
        .trim_start_matches("$ ")
        .trim()
        .to_string()
}

fn few_shot(query: &str) -> Vec<Value> {
    let mut m = Vec::new();
    for (q, c) in SHOTS {
        m.push(json!({"role": "user", "content": q}));
        m.push(json!({"role": "assistant", "content": c}));
    }
    m.push(json!({"role": "user", "content": query}));
    m
}

/// Newer models reject `temperature`; their error says so.
fn temperature_deprecated(err: &str) -> bool {
    err.contains("temperature") && err.contains("deprecated")
}

/// Copy of a request body with `temperature` removed (top level, or Bedrock's `inferenceConfig`).
fn without_temperature(body: &Value) -> Value {
    let mut b = body.clone();
    if let Some(o) = b.as_object_mut() {
        o.remove("temperature");
    }
    if let Some(o) = b.get_mut("inferenceConfig").and_then(Value::as_object_mut) {
        o.remove("temperature");
    }
    b
}

/// POST JSON. Sends temperature 0; if the model says `temperature` is deprecated,
/// retries once without it.
fn post(url: &str, headers: &[(&str, String)], body: Value, secs: u64) -> Result<Value, String> {
    match post_once(url, headers, &body, secs) {
        Err(e) if temperature_deprecated(&e) => {
            post_once(url, headers, &without_temperature(&body), secs)
        }
        r => r,
    }
}

fn post_once(
    url: &str,
    headers: &[(&str, String)],
    body: &Value,
    secs: u64,
) -> Result<Value, String> {
    let mut req = ureq::post(url).timeout(Duration::from_secs(secs));
    for (k, v) in headers {
        req = req.set(k, v);
    }
    req.send_json(body)
        .map_err(|e| match e {
            // surface API error bodies (bad key, unknown model, ...)
            ureq::Error::Status(code, r) => {
                format!("HTTP {code}: {}", r.into_string().unwrap_or_default())
            }
            e => e.to_string(),
        })?
        .into_json::<Value>()
        .map_err(|e| e.to_string())
}

fn ollama(query: &str, system: &str, model: Option<String>) -> Result<String, String> {
    let host = setting("host").unwrap_or_else(|| "http://localhost:11434".into());
    let model = model.unwrap_or_else(|| "qwen2.5-coder:3b".into());
    let mut messages = vec![json!({"role": "system", "content": system})];
    messages.extend(few_shot(query));
    let v = post(
        &format!("{host}/api/chat"),
        &[],
        json!({"model": model, "messages": messages, "stream": false, "keep_alive": "30m",
               "options": {"temperature": 0, "top_k": 1, "num_predict": 128, "stop": ["\n\n"]}}),
        60,
    )
    .map_err(|e| format!("ollama ({host}, model {model}): {e}"))?;
    Ok(v["message"]["content"].as_str().unwrap_or("").to_string())
}

fn anthropic(query: &str, system: &str, model: Option<String>) -> Result<String, String> {
    let key = env::var("PSST_ANTHROPIC_API_KEY")
        .or_else(|_| env::var("ANTHROPIC_API_KEY"))
        .map_err(|_| "anthropic: set ANTHROPIC_API_KEY (or PSST_ANTHROPIC_API_KEY)".to_string())?;
    let base =
        env::var("PSST_ANTHROPIC_BASE").unwrap_or_else(|_| "https://api.anthropic.com".into());
    let model = model.unwrap_or_else(|| "claude-haiku-4-5".into());
    let v = post(
        &format!("{base}/v1/messages"),
        &[
            ("x-api-key", key),
            ("anthropic-version", "2023-06-01".into()),
        ],
        json!({"model": model, "system": system, "messages": few_shot(query),
               "max_tokens": 128, "temperature": 0}),
        30,
    )
    .map_err(|e| format!("anthropic: {e}"))?;
    Ok(v["content"][0]["text"].as_str().unwrap_or("").to_string())
}

fn openai(query: &str, system: &str, model: Option<String>) -> Result<String, String> {
    let key = env::var("PSST_OPENAI_API_KEY")
        .or_else(|_| env::var("OPENAI_API_KEY"))
        .map_err(|_| "openai: set OPENAI_API_KEY (or PSST_OPENAI_API_KEY)".to_string())?;
    // Any OpenAI-compatible server works (LM Studio, vLLM, llama.cpp, OpenRouter...)
    let base = env::var("PSST_OPENAI_BASE").unwrap_or_else(|_| "https://api.openai.com/v1".into());
    let model = model.unwrap_or_else(|| "gpt-4o-mini".into());
    let mut messages = vec![json!({"role": "system", "content": system})];
    messages.extend(few_shot(query));
    let v = post(
        &format!("{base}/chat/completions"),
        &[("Authorization", format!("Bearer {key}"))],
        json!({"model": model, "messages": messages, "temperature": 0, "max_tokens": 128}),
        30,
    )
    .map_err(|e| format!("openai: {e}"))?;
    Ok(v["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .to_string())
}

/// Amazon Bedrock via the Converse API, reusing the same AWS identity as Claude Code.
/// - AWS_BEARER_TOKEN_BEDROCK set -> direct HTTPS with bearer token (no AWS CLI needed)
/// - otherwise -> `aws bedrock-runtime converse` (profile / SSO / assumed role all work)
///
/// Model: PSST_MODEL, else Claude Code's ANTHROPIC_DEFAULT_HAIKU_MODEL, else a default.
fn bedrock(query: &str, system: &str, model: Option<String>) -> Result<String, String> {
    let model = model
        .or_else(|| env::var("ANTHROPIC_DEFAULT_HAIKU_MODEL").ok())
        .unwrap_or_else(|| "global.anthropic.claude-haiku-4-5-20251001-v1:0".into());
    let region = env::var("AWS_REGION")
        .or_else(|_| env::var("AWS_DEFAULT_REGION"))
        .unwrap_or_else(|_| "us-east-1".into());
    let messages: Vec<Value> = few_shot(query)
        .into_iter()
        .map(|m| json!({"role": m["role"], "content": [{"text": m["content"]}]}))
        .collect();
    let sys = json!([{"text": system}]);
    let cfg = json!({"maxTokens": 128, "temperature": 0});

    let v: Value = if let Ok(tok) = env::var("AWS_BEARER_TOKEN_BEDROCK") {
        let enc = model.replace(':', "%3A");
        // PSST_BEDROCK_ENDPOINT lets tests (and VPC endpoints) replace the default host.
        let endpoint = env::var("PSST_BEDROCK_ENDPOINT")
            .unwrap_or_else(|_| format!("https://bedrock-runtime.{region}.amazonaws.com"));
        post(
            &format!("{endpoint}/model/{enc}/converse"),
            &[("Authorization", format!("Bearer {tok}"))],
            json!({"messages": messages, "system": sys, "inferenceConfig": cfg}),
            30,
        )
        .map_err(|e| format!("bedrock: {e}"))?
    } else {
        let messages = Value::Array(messages).to_string();
        let converse = |cfg: &Value| -> Result<Value, String> {
            let out = Command::new("aws")
                .args(["bedrock-runtime", "converse", "--region", &region, "--model-id", &model,
                       "--messages", &messages, "--system", &sys.to_string(),
                       "--inference-config", &cfg.to_string(), "--output", "json"])
                .output()
                .map_err(|e| format!("bedrock: cannot run `aws` ({e}); install AWS CLI v2 or set AWS_BEARER_TOKEN_BEDROCK"))?;
            if !out.status.success() {
                return Err(format!(
                    "bedrock (region {region}, model {model}): {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            serde_json::from_slice(&out.stdout).map_err(|e| format!("bedrock: bad response: {e}"))
        };
        match converse(&cfg) {
            // same one-shot retry as post(): newer models reject `temperature`
            Err(e) if temperature_deprecated(&e) => {
                let mut retry = cfg.clone();
                if let Some(o) = retry.as_object_mut() {
                    o.remove("temperature");
                }
                converse(&retry)?
            }
            r => r?,
        }
    };
    Ok(v["output"]["message"]["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string())
}

/// Reuse an already-authenticated Claude Code install via headless mode.
/// Slower to start than a raw API call, but needs no key of its own.
fn claude_code(query: &str, system: &str, model: Option<String>) -> Result<String, String> {
    let bin = env::var("PSST_CLAUDE_BIN").unwrap_or_else(|_| "claude".into());
    let model = model.unwrap_or_else(|| "haiku".into());
    let examples: String = SHOTS
        .iter()
        .map(|(q, c)| format!("Request: {q}\nCommand: {c}\n"))
        .collect();
    let prompt = format!("{examples}Request: {query}\nCommand:");
    let out = Command::new(&bin)
        .args([
            "-p",
            &prompt,
            "--model",
            &model,
            "--system-prompt",
            system,
            "--tools",
            "",
            "--output-format",
            "text",
        ])
        // neutral cwd so no project CLAUDE.md / files get pulled into context
        .current_dir(env::temp_dir())
        .output()
        .map_err(|e| format!("claude-code: cannot run `{bin}`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "claude-code: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn run(backend: &str, q: &str, sys: &str, model: Option<String>) -> Result<String, String> {
    match backend {
        "ollama" => ollama(q, sys, model),
        "bedrock" => bedrock(q, sys, model),
        "anthropic" => anthropic(q, sys, model),
        "openai" => openai(q, sys, model),
        "claude-code" | "claude" => claude_code(q, sys, model),
        other => Err(format!(
            "unknown PSST_BACKEND '{other}' (ollama|bedrock|anthropic|openai|claude-code|auto)"
        )),
    }
}

/// The shell function for `psst-bin init <shell>`, embedded from shell/.
fn init_script(shell: &str) -> Option<&'static str> {
    match shell {
        "zsh" => Some(include_str!("../shell/psst.zsh")),
        "bash" => Some(include_str!("../shell/psst.bash")),
        _ => None,
    }
}

const HELP: &str = "psst: turn a request into a shell command, preloaded at your next prompt

usage:
  psst \"what you want to do\"
  psst --setup     detect/choose a backend (ollama, bedrock, claude-code, anthropic, openai)
  psst --config    show the active backend, model and config path
  psst-bin init zsh|bash   print the shell function (eval it from your rc file)
  psst --help

env overrides: PSST_BACKEND, PSST_MODEL, PSST_HOST (see README)";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--setup") => return setup::run(),
        // Exactly `init <shell>`; longer input such as `init a git repo` stays a query.
        Some("init") if args.len() == 2 => {
            return match init_script(&args[1]) {
                Some(script) => print!("{script}"),
                None => {
                    eprintln!(
                        "psst: unsupported shell '{}' (supported: zsh, bash)",
                        args[1]
                    );
                    exit(2);
                }
            };
        }
        Some("--help") | Some("-h") => return println!("{HELP}"),
        Some("--config") => {
            println!(
                "backend: {}\nmodel:   {}\nconfig:  {}",
                setting("backend").unwrap_or_else(|| "ollama (default)".into()),
                setting("model").unwrap_or_else(|| "(backend default)".into()),
                setup::config_path().display()
            );
            return;
        }
        _ => {}
    }
    let query = args.join(" ");
    if query.trim().is_empty() {
        eprintln!("usage: psst \"what you want to do\"   (first time? run: psst --setup)");
        exit(2);
    }
    let system = system_prompt();
    let model = setting("model");
    let backend = setting("backend").unwrap_or_else(|| "ollama".into());

    let tty = std::io::stderr().is_terminal();
    if tty {
        eprint!("thinking…");
    }

    let result = if backend == "auto" {
        // PSST_MODEL is backend-specific, so it is ignored in auto mode
        let mut errs = Vec::new();
        let mut found = None;
        for b in ["ollama", "bedrock", "anthropic", "openai", "claude-code"] {
            match run(b, &query, &system, None) {
                Ok(s) if !clean(&s).is_empty() => {
                    found = Some(s);
                    break;
                }
                Ok(_) => errs.push(format!("{b}: empty reply")),
                Err(e) => errs.push(e),
            }
        }
        found.ok_or_else(|| errs.join("\n"))
    } else {
        run(&backend, &query, &system, model)
    };

    if tty {
        eprint!("\r\x1b[K");
    }
    match result {
        Ok(raw) => {
            let cmd = clean(&raw);
            if cmd.is_empty() {
                eprintln!("psst: model returned no command");
                exit(1);
            }
            println!("{cmd}");
        }
        Err(e) => {
            eprintln!("psst: {e}");
            exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{clean, setting, temperature_deprecated, without_temperature};
    use serde_json::json;

    #[test]
    fn temperature_is_removed_at_top_level_and_in_inference_config() {
        let b = without_temperature(&json!({"temperature": 0, "max_tokens": 1}));
        assert_eq!(b, json!({"max_tokens": 1}));
        let b =
            without_temperature(&json!({"inferenceConfig": {"temperature": 0, "maxTokens": 1}}));
        assert_eq!(b, json!({"inferenceConfig": {"maxTokens": 1}}));
    }

    #[test]
    fn only_deprecation_errors_trigger_the_retry() {
        assert!(temperature_deprecated(
            "HTTP 400: `temperature` is deprecated for this model."
        ));
        assert!(!temperature_deprecated("HTTP 401: bad key"));
        assert!(!temperature_deprecated(
            "temperature must be between 0 and 1"
        ));
    }

    /// Env and the config file are process-global, so every precedence check lives in one test.
    #[test]
    fn setting_prefers_env_over_config_file() {
        let dir = std::env::temp_dir().join(format!("psst-unit-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("psst")).unwrap();
        std::fs::write(dir.join("psst/config"), "backend=openai\n").unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &dir);

        std::env::set_var("PSST_BACKEND", "ollama");
        assert_eq!(
            setting("backend").as_deref(),
            Some("ollama"),
            "env beats config"
        );
        std::env::remove_var("PSST_BACKEND");
        assert_eq!(
            setting("backend").as_deref(),
            Some("openai"),
            "falls back to config"
        );
        assert_eq!(setting("model"), None, "unset everywhere");

        std::fs::remove_file(dir.join("psst/config")).unwrap();
        assert_eq!(
            setting("backend"),
            None,
            "missing config file is not an error"
        );
    }

    #[test]
    fn clean_keeps_sh_prefixed_commands() {
        assert_eq!(clean("sha256sum f"), "sha256sum f");
        assert_eq!(clean("shutdown -h now"), "shutdown -h now");
        assert_eq!(clean("bash -c 'ls'"), "bash -c 'ls'");
    }

    #[test]
    fn clean_strips_fences_prefix_and_extra_lines() {
        assert_eq!(clean("```bash\nls -la\n```"), "ls -la");
        assert_eq!(clean("```\nls\n```"), "ls");
        assert_eq!(clean("`ls`"), "ls");
        assert_eq!(clean("$ ls"), "ls");
        assert_eq!(clean("ls\npwd"), "ls");
        assert_eq!(clean("  \n \t"), "");
        assert_eq!(clean(""), "");
    }
}
