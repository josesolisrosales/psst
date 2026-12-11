# source this from ~/.zshrc
psst() {
  local cmd
  # flags (--setup, --config, --help) talk to the terminal; don't capture their output
  case "$1" in -*) command psst-bin "$@"; return ;; esac
  cmd="$(command psst-bin "$@")" || return $?
  # push onto the editing buffer stack: appears preloaded at the next prompt
  print -z -- "$cmd"
}
