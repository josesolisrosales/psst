mod common;
use common::{run_psst, stderr, stdout, Mock};

const CMD: &str = "aws iam list-users";
const QUERY: &str = "list all iam users in an aws account";

fn ollama_ok() -> String {
    format!(r#"{{"message":{{"content":"{CMD}"}}}}"#)
}
fn openai_ok() -> String {
    format!(r#"{{"choices":[{{"message":{{"content":"{CMD}"}}}}]}}"#)
}
fn anthropic_ok() -> String {
    format!(r#"{{"content":[{{"text":"{CMD}"}}]}}"#)
}
fn bedrock_ok() -> String {
    format!(r#"{{"output":{{"message":{{"content":[{{"text":"{CMD}"}}]}}}}}}"#)
}
const TEMP_ERR: &str = r#"{"error":"`temperature` is deprecated for this model."}"#;

#[test]
fn ollama_returns_only_the_command_on_stdout() {
    let body = ollama_ok();
    let mock = Mock::serve(vec![(200, &body)]);
    let out = run_psst(&[("PSST_HOST", &mock.url)], &[QUERY]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), format!("{CMD}\n"));
    assert_eq!(stderr(&out), "", "no status text when stderr is not a tty");
    let req = &mock.requests()[0];
    assert!(req.starts_with("POST /api/chat "), "{req}");
}

#[test]
fn openai_uses_bearer_key_and_base_url() {
    let body = openai_ok();
    let mock = Mock::serve(vec![(200, &body)]);
    let out = run_psst(
        &[
            ("PSST_BACKEND", "openai"),
            ("PSST_OPENAI_BASE", &mock.url),
            ("OPENAI_API_KEY", "k1"),
        ],
        &[QUERY],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), format!("{CMD}\n"));
    let req = mock.requests().remove(0);
    assert!(req.starts_with("POST /chat/completions "), "{req}");
    assert!(
        req.to_ascii_lowercase()
            .contains("authorization: bearer k1"),
        "{req}"
    );
}

#[test]
fn anthropic_uses_api_key_header() {
    let body = anthropic_ok();
    let mock = Mock::serve(vec![(200, &body)]);
    let out = run_psst(
        &[
            ("PSST_BACKEND", "anthropic"),
            ("PSST_ANTHROPIC_BASE", &mock.url),
            ("ANTHROPIC_API_KEY", "k2"),
        ],
        &[QUERY],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), format!("{CMD}\n"));
    let req = mock.requests().remove(0);
    assert!(req.starts_with("POST /v1/messages "), "{req}");
    assert!(req.to_ascii_lowercase().contains("x-api-key: k2"), "{req}");
}

#[test]
fn bedrock_bearer_encodes_model_id_and_uses_endpoint_override() {
    let body = bedrock_ok();
    let mock = Mock::serve(vec![(200, &body)]);
    let out = run_psst(
        &[
            ("PSST_BACKEND", "bedrock"),
            ("PSST_BEDROCK_ENDPOINT", &mock.url),
            ("AWS_BEARER_TOKEN_BEDROCK", "tok"),
            ("PSST_MODEL", "vendor.model:0"),
        ],
        &[QUERY],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), format!("{CMD}\n"));
    let req = mock.requests().remove(0);
    assert!(
        req.starts_with("POST /model/vendor.model%3A0/converse "),
        "{req}"
    );
    assert!(
        req.to_ascii_lowercase()
            .contains("authorization: bearer tok"),
        "{req}"
    );
}

#[test]
fn http_error_surfaces_status_and_body_with_empty_stdout() {
    let mock = Mock::serve(vec![(401, r#"{"error":"bad key"}"#)]);
    let out = run_psst(
        &[
            ("PSST_BACKEND", "openai"),
            ("PSST_OPENAI_BASE", &mock.url),
            ("OPENAI_API_KEY", "k"),
        ],
        &[QUERY],
    );
    assert!(!out.status.success());
    assert_eq!(stdout(&out), "");
    let err = stderr(&out);
    assert!(err.contains("401") && err.contains("bad key"), "{err}");
}

#[test]
fn empty_json_reply_is_reported_as_no_command() {
    let mock = Mock::serve(vec![(200, "{}")]);
    let out = run_psst(&[("PSST_HOST", &mock.url)], &[QUERY]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).contains("model returned no command"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn unreachable_ollama_names_the_host() {
    let out = run_psst(&[("PSST_HOST", "http://127.0.0.1:1")], &[QUERY]);
    assert!(!out.status.success());
    assert_eq!(stdout(&out), "");
    assert!(stderr(&out).contains("127.0.0.1:1"), "{}", stderr(&out));
}

#[test]
fn missing_api_key_is_a_clear_error() {
    let out = run_psst(&[("PSST_BACKEND", "openai")], &[QUERY]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("OPENAI_API_KEY"), "{}", stderr(&out));
}

#[test]
fn deprecated_temperature_is_retried_once_without_it() {
    let ok = anthropic_ok();
    let mock = Mock::serve(vec![(400, TEMP_ERR), (200, &ok)]);
    let out = run_psst(
        &[
            ("PSST_BACKEND", "anthropic"),
            ("PSST_ANTHROPIC_BASE", &mock.url),
            ("ANTHROPIC_API_KEY", "k"),
        ],
        &[QUERY],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), format!("{CMD}\n"));
    let reqs = mock.requests();
    assert_eq!(reqs.len(), 2);
    assert!(
        reqs[0].contains("\"temperature\""),
        "first request keeps temperature 0"
    );
    assert!(
        !reqs[1].contains("\"temperature\""),
        "retry drops it: {}",
        reqs[1]
    );
}

#[test]
fn deprecated_temperature_retry_works_for_bedrock_inference_config() {
    let ok = bedrock_ok();
    let mock = Mock::serve(vec![(400, TEMP_ERR), (200, &ok)]);
    let out = run_psst(
        &[
            ("PSST_BACKEND", "bedrock"),
            ("PSST_BEDROCK_ENDPOINT", &mock.url),
            ("AWS_BEARER_TOKEN_BEDROCK", "t"),
            ("PSST_MODEL", "m"),
        ],
        &[QUERY],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let reqs = mock.requests();
    assert!(reqs[0].contains("\"temperature\""));
    assert!(!reqs[1].contains("\"temperature\""), "{}", reqs[1]);
    assert!(
        reqs[1].contains("maxTokens"),
        "other inference settings are kept"
    );
}

#[test]
fn other_400_errors_are_not_retried() {
    let mock = Mock::serve(vec![(400, r#"{"error":"bad model"}"#), (200, "{}")]);
    let out = run_psst(
        &[
            ("PSST_BACKEND", "openai"),
            ("PSST_OPENAI_BASE", &mock.url),
            ("OPENAI_API_KEY", "k"),
        ],
        &[QUERY],
    );
    assert!(!out.status.success());
    assert!(stderr(&out).contains("bad model"));
    assert_eq!(mock.requests().len(), 1);
}

/// A fake `aws` on PATH that rejects any call still carrying `temperature`.
fn fake_aws_dir() -> String {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("psst-fake-aws-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("aws");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  *temperature*) echo 'An error occurred (ValidationException) when calling the Converse operation: `temperature` is deprecated for this model.' >&2; exit 254;;\nesac\necho '{}'\n",
            bedrock_ok()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:/usr/bin:/bin", dir.display())
}

#[test]
fn bedrock_aws_cli_path_retries_without_temperature() {
    let path = fake_aws_dir();
    let out = run_psst(
        &[
            ("PSST_BACKEND", "bedrock"),
            ("PSST_MODEL", "m"),
            ("PATH", &path),
        ],
        &[QUERY],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), format!("{CMD}\n"));
}

#[test]
fn bedrock_without_aws_cli_or_token_explains_how_to_fix_it() {
    let out = run_psst(
        &[("PSST_BACKEND", "bedrock"), ("PSST_MODEL", "m")],
        &[QUERY],
    );
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("AWS_BEARER_TOKEN_BEDROCK"), "{err}");
}
