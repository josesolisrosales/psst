# source this from ~/.bashrc
# Bash cannot prefill the readline buffer from a function, so we use a
# one-shot PROMPT_COMMAND that injects the text via a bind -x helper.
__psst_pending=""
__psst_fill() { READLINE_LINE="$__psst_pending"; READLINE_POINT=${#READLINE_LINE}; __psst_pending=""; }
bind -x '"\C-x\C-h": __psst_fill'
__psst_prompt() {
  if [[ -n "$__psst_pending" ]]; then
    # simulate the keybinding once the prompt is drawn (needs bash 4+, tty)
    bind '"\e[0n": "\C-x\C-h"'
    printf '\e[5n'
  fi
}
PROMPT_COMMAND="__psst_prompt${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
psst() {
  local cmd
  # flags (--setup, --config, --help) talk to the terminal; don't capture their output
  case "$1" in -*) command psst-bin "$@"; return ;; esac
  cmd="$(command psst-bin "$@")" || return $?
  __psst_pending="$cmd"
  history -s "$cmd"   # fallback: also reachable with Up-arrow
}
