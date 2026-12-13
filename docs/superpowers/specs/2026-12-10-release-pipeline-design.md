# psst: hardening and automated release pipeline (design)

## Intent
`psst` turns a natural-language request into one shell command preloaded at the
next prompt. The code works; the goal is to make it publishable: tested,
CI-checked, and released automatically to GitHub Releases and a Homebrew tap
with no manual steps beyond merging a release PR.

## Goals
- Clean repo hygiene (fmt, clippy `-D warnings`, lockfile, MIT license).
- `psst-bin init zsh|bash` so `eval "$(psst-bin init zsh)"` works for brew users.
- Unit, mock-server integration, and zsh shell tests.
- CI on PRs/pushes (ubuntu + macos) and a scheduled `cargo audit`.
- Automatic releases: release-plz (version/changelog/tag, no crates.io),
  cargo-dist (macOS arm64/x86_64, Linux x86_64/aarch64, shell installer,
  checksums, attestations, Homebrew publisher).
- Accurate README.

## Non-goals / anti-goals
- No crates.io publishing (`publish = false`).
- No redesign of core behavior: backends, temperature 0, strict system prompt,
  few-shot examples, output cleaning, shell-function + `print -z` design.
- No new runtime dependencies beyond `ureq` and `serde_json`.
- Never edit a user's rc file; never commit credentials.

## Constraints
- Feature branch + PR; never push to `main`, no force push, no history rewrite,
  new commits only, one commit per task, imperative messages.
- Pin third-party actions to commit SHAs; minimal `permissions:`.
- Check current cargo-dist / release-plz docs rather than memory.

## Decisions
- Package `psst-cli` (`publish = false`); binary `psst-bin`; shell function `psst`.
  Homebrew formula `psst-cli` (cargo-dist names it after the package).
  `brew install josesolisrosales/tap/psst-cli`. `psst` is a Spotify cask in
  homebrew/cask, and `psst-cli` is taken on crates.io (irrelevant now).
- Repo `josesolisrosales/psst`; tap `josesolisrosales/homebrew-tap`; MIT.

## Approaches
One sensible way, dictated by the existing architecture and the requested
tooling. Alternatives to release-plz/cargo-dist were not pursued; crates.io
was dropped by the user (tap + GitHub Releases suffice).

## Tasks (one commit each)
1. Hygiene  2. Shell integration (`init`, `--setup` rc check)  3. Tests
4. CI  5. Release automation  6. README

## Verify rather than assume
- `claude -p` flags in `claude_code()` against `claude --help`.
- Bedrock default model ID: verify or remove.
- bash `bind -x` integration in bash 4/5; document macOS bash 3.2 status.
- Real run against Ollama if available.
- `dist plan` and release-plz dry-runs; report results.

## Manual one-time steps for the owner
- Create empty `josesolisrosales/homebrew-tap`.
- Fine-grained PAT (contents: write on the tap) saved as secret `HOMEBREW_TAP_TOKEN`.
- Settings > Actions: allow Actions to create PRs; release-plz token if the
  release PR must trigger CI.
- Optional branch protection on `main`.

## Update 2026-12-13: release-please replaces release-plz
The repository uses SHA-256 object IDs, which release-plz's libgit2 cannot open, so its
release-PR job failed (`unknown object format 'sha256'`). Versioning and changelog now use
release-please (GitHub API only). It creates the tag and GitHub Release; cargo-dist's host
job attaches artifacts to the existing Release instead of creating it. The `release-pr`
secret `RELEASE_PLZ_TOKEN` is reused (name kept; it is a fine-grained PAT).
