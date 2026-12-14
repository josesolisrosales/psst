# psst

Turn a plain-English request into **one shell command**, preloaded at your next prompt. You read it, edit it if you like, and press Enter. `psst` never runs anything itself.

```
$ psst "command to list all iam users in an aws account"
$ aws iam list-users        <- already typed at the prompt, not executed
```

It is built to work with small local models (the default is `qwen2.5-coder:3b` on [Ollama](https://ollama.com)), because the task is narrow: temperature 0, a strict system prompt, a few worked examples, and output cleanup. Cloud backends are optional.

## Install

**Homebrew** (macOS and Linux):

```sh
brew install josesolisrosales/tap/psst-cli
```

(Use the full tap path. `psst` alone is the name of an unrelated Spotify cask in Homebrew.)

**Shell installer** (downloads a prebuilt binary from the latest GitHub Release):

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/josesolisrosales/psst/releases/latest/download/psst-cli-installer.sh | sh
```

**Release binary:** download the archive for your platform from the [Releases page](https://github.com/josesolisrosales/psst/releases), verify it against the published `.sha256` file, and put `psst-bin` on your `PATH`. Builds exist for macOS and Linux, on arm64 and x86_64.

**From source** (needs a Rust toolchain):

```sh
cargo install --git https://github.com/josesolisrosales/psst --locked
```

All of these install a binary named `psst-bin`. The `psst` command you type is a small shell function that calls it (see below).

## Set up

1. Add the shell function to your rc file. This is the step that makes the command appear at your prompt.

   zsh (`~/.zshrc`):

   ```sh
   eval "$(psst-bin init zsh)"
   ```

   bash 4+ (`~/.bashrc`):

   ```sh
   eval "$(psst-bin init bash)"
   ```

   Restart your shell afterwards.

2. Pick a backend:

   ```sh
   psst-bin --setup
   ```

   Setup detects what is available (Ollama, AWS Bedrock, Claude Code, Anthropic and OpenAI keys), recommends one, lets you choose another, saves the choice, and runs a smoke test. At the end it checks whether your rc file already loads the function and prints the line to add if not. It never edits your rc file.

`psst-bin --config` shows the active backend, model and config path. `psst-bin --help` lists the options.

## Why a shell function?

A child process cannot edit its parent shell's input line. The function runs `psst-bin` (which prints only the command to stdout; status and errors go to stderr) and then places the result in your editing buffer: zsh uses `print -z`; bash uses a readline binding.

## Backends

Choose with `PSST_BACKEND` or `backend=` in the config file. Default: `ollama`.

| Backend | Needs | Default model | Notes |
|---|---|---|---|
| `ollama` | A running Ollama server | `qwen2.5-coder:3b` | Local and private. Server URL: `PSST_HOST` (default `http://localhost:11434`). |
| `bedrock` | `AWS_BEARER_TOKEN_BEDROCK`, or the AWS CLI v2 with a valid session | `PSST_MODEL`, else `ANTHROPIC_DEFAULT_HAIKU_MODEL`, else `global.anthropic.claude-haiku-4-5-20251001-v1:0` | Uses the Converse API. Region from `AWS_REGION` or `AWS_DEFAULT_REGION` (default `us-east-1`). `PSST_BEDROCK_ENDPOINT` overrides the endpoint URL (for example a VPC endpoint). |
| `anthropic` | `ANTHROPIC_API_KEY` (or `PSST_ANTHROPIC_API_KEY`) | `claude-haiku-4-5` | `PSST_ANTHROPIC_BASE` overrides the API base URL. |
| `openai` | `OPENAI_API_KEY` (or `PSST_OPENAI_API_KEY`) | `gpt-4o-mini` | Any OpenAI-compatible server works (LM Studio, vLLM, llama.cpp, OpenRouter): set `PSST_OPENAI_BASE` (default `https://api.openai.com/v1`). |
| `claude-code` | The `claude` CLI, signed in | `haiku` | Runs `claude -p` headless; slower to start, but needs no key of its own. `PSST_CLAUDE_BIN` points at a different binary. |
| `auto` | Any of the above | each backend's default | Tries ollama, bedrock, anthropic, openai, then claude-code, and uses the first that answers. `PSST_MODEL` is ignored in this mode. |

Models that reject the `temperature` parameter (some newer Claude models) are handled automatically: `psst` sends temperature 0, and if the API says it is deprecated, retries once without it.

### Settings

Each setting resolves in this order: environment variable `PSST_<NAME>` (for example `PSST_BACKEND`, `PSST_MODEL`, `PSST_HOST`), then the config file `~/.config/psst/config` (or `$XDG_CONFIG_HOME/psst/config`), a `key=value` file written with mode 0600. API keys are never written to disk; they must come from environment variables.

## Privacy

- With **Ollama**, your request never leaves your machine.
- With **cloud backends** (`bedrock`, `anthropic`, `openai`, `claude-code`), the request text you type is sent to that provider, along with your shell name and OS. Don't put secrets in requests.
- **Bedrock** residency follows the region and model ID you configure: `AWS_REGION` picks the endpoint, and region-locked inference profile IDs (for example `eu.` or `us.` prefixed) keep inference within that geography, while `global.` profiles may be served from any region.
- `psst` sends nothing else: no telemetry, no command history, no file contents.

## Troubleshooting

| Symptom | Likely cause |
|---|---|
| `psst: command not found`, or nothing appears at the prompt | The shell function isn't loaded. Add the `eval` line to your rc file and restart the shell. `type psst` should say it is a function. |
| `ollama (...): ... Connection refused` | Ollama isn't running (`ollama serve`) or `PSST_HOST` is wrong. |
| `model ... not found` from Ollama | Pull it: `ollama pull qwen2.5-coder:3b`, or pick another model with `psst-bin --setup`. |
| `HTTP 401` from a cloud backend | Bad or missing API key. Check the environment variable for that backend. |
| Bedrock `ValidationException` about the model | The model ID isn't available in your region, or your account can't use it. Set `PSST_MODEL` to an inference profile you can call. Geo-prefixed profiles must be used from a region in that geography. |
| Bedrock: `Token has expired` | Re-run `aws sso login`. |
| `psst: model returned no command` | The model replied with nothing usable. Retry, rephrase, or try a larger model. |
| The command is wrong | These are small models and they can be wrong. Always read the line before pressing Enter. |

## Limitations

- **bash needs version 4 or newer** and a terminal that answers the `ESC[5n` status request (most do). macOS ships bash 3.2, which does not preload the line; there the command is only added to your history (press Up). Use zsh, or install a newer bash (`brew install bash`). zsh is the primary target.
- One command per request; `psst` does not run commands, chain them into scripts, or hold a conversation.
- `psst-bin init <shell>` is a subcommand only when it is exactly those two words. A longer request that begins with "init" (`psst init a git repo`) is treated as a request.
- Output quality depends entirely on the model you choose.
- Windows is not supported.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                          # unit tests and mock-server backend tests
zsh tests/shell/zsh_test.zsh        # drives an interactive zsh through a pty
python3 -I tests/shell/bash_test.py # drives bash 4+ through a pty (skips on bash 3.2)
```

Releases are automated. [release-please](https://github.com/googleapis/release-please) keeps a release PR open that bumps the version (`Cargo.toml`, `Cargo.lock`) and writes `CHANGELOG.md` from [conventional commits](https://www.conventionalcommits.org) (`feat:` bumps the minor version, `fix:` the patch; before 1.0, breaking changes bump the minor version). Merging that PR creates the `v<version>` tag and GitHub Release, and [cargo-dist](https://github.com/axodotdev/cargo-dist) then builds the binaries, attaches them to the Release, and updates the Homebrew tap.

## License

MIT. See [LICENSE](LICENSE).
