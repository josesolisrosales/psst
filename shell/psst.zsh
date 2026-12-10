# source this from ~/.zshrc
psst() {
  local cmd
  cmd="$(command psst-bin "$@")" || return $?
  # push onto the editing buffer stack: appears preloaded at the next prompt
  print -z -- "$cmd"
}
