# psst Release Pipeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Harden `psst` (tests, `init` subcommand, CI) and publish releases automatically to GitHub Releases and a Homebrew tap.

**Architecture:** Existing single-binary crate (`src/main.rs`, `src/setup.rs`, `shell/*`). Tests are inline unit tests plus black-box integration tests that run the built binary against an in-test mock HTTP server (std only). Releases: release-plz opens version PRs and pushes tags; cargo-dist builds artifacts and updates the tap.

**Tech Stack:** Rust 2021, `ureq` 2, `serde_json` 1 (no new runtime or dev dependencies), GitHub Actions, release-plz, cargo-dist (`dist`), zsh/bash.

**Spec:** `docs/superpowers/specs/2026-12-10-release-pipeline-design.md`

## Global Constraints

- Package name `psst-cli`, `publish = false`; `[[bin]] name = "psst-bin"`; shell function `psst`; formula `psst-cli`.
- Repo `josesolisrosales/psst`; tap `josesolisrosales/homebrew-tap`; license MIT.
- Work only on branch `feature/release-pipeline`; one commit per task, imperative messages; no amend, no force push, never push `main`.
- Dependencies stay `ureq` + `serde_json`; any addition needs written justification in the commit message.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` must pass; fix warnings, never `#[allow]` them.
- Do not change core behavior (backends, temperature 0, `SYSTEM`, `SHOTS`, function/`print -z` design) without asking the user.
- Third-party actions pinned to commit SHAs; workflow `permissions:` minimal; no credentials committed.
- Check current cargo-dist and release-plz docs before writing their config.

## Review Focus

- Commands starting with `sh`/`bash` (`sha256sum f`, `shutdown -h now`, `bash -c 'x'`): `clean()` must not mangle them. (Current code does: Task 2.)
- Query beginning with the word `init` (e.g. `psst init a git repo`): must be treated as a query, not the subcommand. (Task 3.)
- Missing config file / unreadable `HOME` / `XDG_CONFIG_HOME` unset: `config_get` returns `None`, no panic. (Task 4.)
- Mock server returning HTTP 401 with a JSON body, or `{}`: binary exits non-zero with a meaningful stderr message, empty stdout. (Task 4.)
- stdout must contain only the command (status goes to stderr) so the shell function captures it cleanly. (Task 4.)

---

### Task 1: Project hygiene

**Files:**
- Create: `.gitignore` (`target/`), `LICENSE` (MIT, holder "Jose Solis", year 2026), `Cargo.lock` (generated)
- Modify: `Cargo.toml`; all of `src/*.rs` (fmt/clippy fixes)

**Interfaces:** Produces package `psst-cli` with binary `psst-bin` (consumed by every later task via `env!("CARGO_BIN_EXE_psst-bin")`).

- [ ] **Step 1:** In `Cargo.toml` set `name = "psst-cli"`, add `publish = false`, `license = "MIT"`, `repository = "https://github.com/josesolisrosales/psst"`, `description`, `rust-version` (the lowest that builds; check with `cargo build`), keep `[[bin]]` and `[profile.release]`.
- [ ] **Step 2:** Run `cargo fmt && cargo clippy --all-targets -- -D warnings`; fix every warning in code (no `#[allow]`).
- [ ] **Step 3:** Run `cargo build --release && ./target/release/psst-bin --help`. Expected: help text prints.
- [ ] **Step 4:** Commit `.gitignore LICENSE Cargo.toml Cargo.lock src shell` as "Add project hygiene files and rename package to psst-cli".

### Task 2: Verify external assumptions and fix known defects

**Files:** Modify `src/main.rs` (`clean`, `claude_code`, `bedrock`), `src/setup.rs` (`detect_bedrock`).

**Interfaces:** Produces `const DEFAULT_BEDROCK_MODEL` removal-or-confirmation, and a corrected `claude_code`. Later tasks assume `clean(raw: &str) -> String` keeps its signature.

- [ ] **Step 1: Failing test** in `src/main.rs` `#[cfg(test)] mod tests`: `clean_keeps_sh_prefixed_commands` asserting `clean("sha256sum f") == "sha256sum f"`, `clean("shutdown -h now") == "shutdown -h now"`, `clean("bash -c 'ls'") == "bash -c 'ls'"`.
- [ ] **Step 2:** Run `cargo test clean_keeps_sh` → FAIL (current `trim_start_matches("sh")` strips the prefix).
- [ ] **Step 3:** Change `clean` so the language tag (`bash`/`sh`) is removed only when it directly follows an opening ``` fence (strip the fence line, then take the first non-empty line). Keep `$ ` prefix and backtick trimming.
- [ ] **Step 4:** Run `cargo test` → PASS.
- [ ] **Step 5: Claude Code flags.** Run `claude --help` and `claude -p "say hi" --model haiku --system-prompt "x" --tools "" --output-format text` from `/tmp`. Fix flags in `claude_code()` if rejected. Record result in the commit message.
- [ ] **Step 6: Bedrock default model.** Verify `global.anthropic.claude-haiku-4-5-20251001-v1:0` via `aws bedrock list-inference-profiles` (if credentials exist) or AWS docs. If unverifiable, remove the default in `bedrock()` and `detect_bedrock()` and return an error "bedrock: set PSST_MODEL (or ANTHROPIC_DEFAULT_HAIKU_MODEL)". Ask the user if no credentials are available.
- [ ] **Step 7:** Commit "Fix clean() prefix stripping and verify claude-code and bedrock defaults".

### Task 3: Shell integration (`init`, setup rc check)

**Files:** Modify `src/main.rs` (arg dispatch, `HELP`), `src/setup.rs`. Test: inline + `tests/init.rs`.

**Interfaces:**
- Produces `fn init_script(shell: &str) -> Option<&'static str>` in `src/main.rs`, using `include_str!("../shell/psst.zsh")` / `psst.bash`.
- Produces `pub fn rc_has_integration(rc_text: &str) -> bool` in `src/setup.rs` (true if text contains `psst-bin init` or `psst.zsh`/`psst.bash`) and `pub fn integration_hint() -> String` (detects shell from `$SHELL`, returns the exact line `eval "$(psst-bin init zsh)"` and the rc path `~/.zshrc` or `~/.bashrc`, or "already installed").

- [ ] **Step 1: Failing tests** `tests/init.rs`: running `psst-bin init zsh` stdout equals `shell/psst.zsh` contents; `init bash` likewise; `init fish` exits non-zero with a message listing zsh|bash; `psst-bin init a git repo` (3 args) is treated as a query (fails with a backend error, not an init error). Unit tests for `rc_has_integration` (present/absent).
- [ ] **Step 2:** Run `cargo test init` → FAIL.
- [ ] **Step 3:** Implement. `init` is a subcommand only when `args[0] == "init"` and `args.len() == 2`; a two-word query `psst init zsh` is accepted as that tradeoff and documented in `HELP`. Update `HELP` text.
- [ ] **Step 4:** End `setup::run()` by reading the rc file for the detected shell and printing `integration_hint()`. Never write the rc file.
- [ ] **Step 5:** Run `cargo test` → PASS; run `cargo clippy --all-targets -- -D warnings`.
- [ ] **Step 6:** Commit "Add init subcommand and rc-file check to setup".

### Task 4: Tests

**Files:**
- Modify: `src/main.rs`, `src/setup.rs` (unit tests; extract `fn parse_config(text: &str, key: &str) -> Option<String>` from `config_get`); `bedrock()` gets endpoint override `PSST_BEDROCK_ENDPOINT` (default `https://bedrock-runtime.{region}.amazonaws.com`) so the bearer path is mockable.
- Create: `tests/common/mod.rs`, `tests/backends.rs`, `tests/shell/zsh_test.zsh`

**Interfaces:**
- Produces `tests/common/mod.rs`: `struct Mock { pub url: String, .. }`, `Mock::serve(status: u16, body: &str) -> Mock` (std `TcpListener` on `127.0.0.1:0`, serves one request on a thread, stores raw request), `Mock::request(self) -> String`, and `fn run_psst(envs: &[(&str,&str)], args: &[&str]) -> std::process::Output` which sets `XDG_CONFIG_HOME` and `HOME` to a fresh dir under `std::env::temp_dir()`, clears `PSST_*`, `AWS_*`, `ANTHROPIC_*`, `OPENAI_*`.

- [ ] **Step 1: Unit tests** (all in-file): `clean` cases (fenced block with `bash` tag → first command; `$ ls` → `ls`; multi-line → first line; empty/whitespace → `""`); `parse_config` (key=value, spaces around `=`, comments/blank lines, missing key, empty value → `None`); `setting` precedence in one env-mutating test using a temp `XDG_CONFIG_HOME` containing `backend=openai`: with `PSST_BACKEND=ollama` set, `setting("backend") == Some("ollama")`; after `remove_var`, it returns `Some("openai")`; with no config, `None`. `config_get` on a missing file → `None`.
- [ ] **Step 2:** Run `cargo test --bins` → PASS (refactor made them pass; confirm each fails first by temporarily breaking `clean` if in doubt).
- [ ] **Step 3: Integration tests** `tests/backends.rs`, one test per backend, each asserting stdout is exactly `"aws iam list-users\n"`, exit 0, and the captured request contains the expected path and header:
  - `ollama`: `PSST_HOST=<mock>`; body `{"message":{"content":"aws iam list-users"}}`; path `/api/chat`.
  - `openai`: `PSST_OPENAI_BASE=<mock>`, `OPENAI_API_KEY=x`; body `{"choices":[{"message":{"content":"aws iam list-users"}}]}`; path `/chat/completions`; `Authorization: Bearer x`.
  - `anthropic`: `PSST_ANTHROPIC_BASE=<mock>`, `ANTHROPIC_API_KEY=x`; body `{"content":[{"text":"aws iam list-users"}]}`; path `/v1/messages`; `x-api-key: x`.
  - `bedrock` bearer: `PSST_BEDROCK_ENDPOINT=<mock>`, `AWS_BEARER_TOKEN_BEDROCK=t`, `PSST_MODEL=m:0`; body `{"output":{"message":{"content":[{"text":"aws iam list-users"}]}}}`; path `/model/m%3A0/converse`.
  - Failure cases: HTTP 401 with `{"error":"bad key"}` → non-zero exit, stderr contains `401` and `bad key`, stdout empty; body `{}` → exit 1, stderr `model returned no command`; ollama unreachable (`PSST_HOST=http://127.0.0.1:1`) → non-zero, stderr names the host.
  - stdout-purity: for the ollama success case assert stderr is not mixed into stdout (the "thinking…" text only appears when stderr is a TTY).
- [ ] **Step 4:** Run `cargo test` → bedrock tests FAIL first (no endpoint override), then implement `PSST_BEDROCK_ENDPOINT` in `bedrock()` → PASS.
- [ ] **Step 5: zsh test** `tests/shell/zsh_test.zsh`: uses `zmodload zsh/zpty`, starts `zsh -f -i` in a pty with a fake `psst-bin` (script in a temp dir prepended to `PATH` that echoes `echo hello`), sources `shell/psst.zsh`, defines a widget bound to `^T` that writes `$BUFFER` to a temp file, sends `psst x`, Enter, then `^T`; asserts the file contains `echo hello`. Exit 0 pass, 1 fail; prints SKIP and exits 0 if zsh/zpty are unavailable.
- [ ] **Step 6: bash.** In a scratch dir outside the repo, drive interactive bash 5 and bash 3.2 (`/bin/bash` on macOS) in a pty (python `-I` with `pty`) to check whether the `bind -x` approach preloads the line. Do not commit the scratch script. If reliable on bash 5, add `tests/shell/bash_test.sh` mirroring the zsh test; otherwise document the finding for the README (Task 7). Record versions tested.
- [ ] **Step 7:** Run `cargo test && zsh tests/shell/zsh_test.zsh`; commit "Add unit, mock-backend and zsh shell tests".

### Task 5: CI

**Files:** Create `.github/workflows/ci.yml`, `.github/workflows/audit.yml`, `.github/dependabot.yml`.

- [ ] **Step 1:** Resolve SHAs: `gh api repos/actions/checkout/commits/<tag> --jq .sha` for each action used (`actions/checkout`, a Rust toolchain setup or plain `rustup`, `Swatinem/rust-cache` optional). Add a trailing `# vX.Y.Z` comment on each pinned line.
- [ ] **Step 2:** `ci.yml`: triggers `pull_request` and `push` to `main`; `permissions: contents: read`; matrix `ubuntu-latest`, `macos-latest`; steps: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, install zsh on ubuntu (`sudo apt-get install -y zsh`), run `zsh tests/shell/zsh_test.zsh`.
- [ ] **Step 3:** `audit.yml`: `schedule` weekly plus `workflow_dispatch`; `permissions: contents: read`; installs and runs `cargo audit` (use `cargo install cargo-audit --locked`; no third-party action).
- [ ] **Step 4:** `dependabot.yml`: ecosystems `cargo` and `github-actions`, weekly, directory `/`.
- [ ] **Step 5:** Validate YAML (`actionlint` if available; otherwise `ruby -ryaml` or `python3 -I -c` parse). Commit "Add CI, audit and dependabot configuration".

### Task 6: Automatic releases

**Files:** Create `release-plz.toml`, `.github/workflows/release-plz.yml`, `dist-workspace.toml`, `.github/workflows/release.yml` (generated); modify `Cargo.toml` (`[profile.dist]` if generated).

- [ ] **Step 1: Read current docs** for cargo-dist (installers `shell`, `homebrew`; `tap`; `publish-jobs`; `github-attestations`; custom Homebrew caveats) and release-plz (behavior with `publish = false`, `git_release_enable`, tag push triggering other workflows).
- [ ] **Step 2:** Install `dist` (`cargo install cargo-dist --locked` or the official installer), run `dist init` non-interactively and set: targets `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`; installers `shell` and `homebrew`; `tap = "josesolisrosales/homebrew-tap"`; `publish-jobs = ["homebrew"]`; `github-attestations = true`; checksums on.
- [ ] **Step 3: Caveat.** If cargo-dist supports custom caveats, add: `Add to ~/.zshrc: eval "$(psst-bin init zsh)"`. If it does not, report that to the user with the alternatives (README + post-install note in the shell installer) instead of inventing a workaround.
- [ ] **Step 4:** `release-plz.toml`: `git_release_enable = false` (cargo-dist creates the GitHub Release), `git_tag_enable = true`, `publish = false`, changelog on. `release-plz.yml`: on push to `main`, jobs `release-plz release` and `release-plz release-pr`, `permissions` minimal, using secret `RELEASE_PLZ_TOKEN` (PAT) for checkout/push so tag pushes trigger `release.yml` (events from `GITHUB_TOKEN` do not trigger workflows).
- [ ] **Step 5: SHA pinning conflict.** Generated `release.yml` uses tag refs. Set `allow-dirty = ["ci"]` in `dist-workspace.toml`, pin its actions to SHAs by hand (same method as Task 5), and note in the commit message that `dist generate` will need re-pinning on upgrade.
- [ ] **Step 6: Dry runs.** `dist plan` (expect 4 target artifacts + installer + formula), `dist build --artifacts=local` on the host target, `release-plz update --dry-run` (or `release-plz release-pr --dry-run` if available). Report each result verbatim, including anything that cannot run without secrets.
- [ ] **Step 7:** Commit "Add release-plz and cargo-dist release pipeline".

### Task 7: README

**Files:** Create `README.md`.

- [ ] **Step 1:** Write sections: demo (the `psst "command to list all iam users in an aws account"` example), install (`brew install josesolisrosales/tap/psst-cli`, shell installer URL from the release, manual binary download), `psst --setup`, shell integration (`eval "$(psst-bin init zsh)"` / `bash`, with the Task 4 bash findings and macOS bash 3.2 status), backend table (env vars, defaults, local vs cloud), privacy (local-first; cloud backends send the request text; Bedrock uses `AWS_REGION` and the model ID for residency), troubleshooting (ollama not running, no model pulled, bad key, bedrock region/model errors, nothing appears at prompt → function not loaded), limitations (bash, one command only, a request beginning `init <shell>` is the subcommand, Homebrew cask `psst` is an unrelated Spotify client).
- [ ] **Step 2:** Verify every command and env var in the README against `src/*.rs` and `--help` output (grep each `PSST_*` name).
- [ ] **Step 3:** Commit "Add README".

### Task 8: Final verification and PR

- [ ] **Step 1:** Run `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && zsh tests/shell/zsh_test.zsh`. Expected: all pass.
- [ ] **Step 2:** If Ollama is running, run `psst-bin "list files in the current directory"` for real and record the output; otherwise state that it was not tested against a real model.
- [ ] **Step 3:** `git push -u origin feature/release-pipeline`, then `gh pr create` with a body summarizing tasks, dry-run results, and the manual checklist below. Watch CI until green and fix real failures.
- [ ] **Step 4:** Report to the user the manual one-time checklist: create `josesolisrosales/homebrew-tap`; PAT with contents write on the tap as secret `HOMEBREW_TAP_TOKEN`; PAT for release-plz as secret `RELEASE_PLZ_TOKEN`; Settings → Actions → allow Actions to create pull requests; optional branch protection on `main`.
