#!/usr/bin/env zsh
# Checks that shell/psst.zsh preloads psst-bin's output into the NEXT prompt's edit
# buffer (not executed). Drives a real interactive zsh through a pty with a fake psst-bin.
# Usage: zsh tests/shell/zsh_test.zsh        exit 0 = pass (or skipped), 1 = fail
zmodload zsh/zpty 2>/dev/null || { print "SKIP: zsh/zpty not available"; exit 0 }

root=${0:A:h:h:h}
tmp=$(mktemp -d) || exit 1
trap 'zpty -d z 2>/dev/null; rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"

# Fake backend: prints a fixed command, or fails when asked to ("boom").
cat > "$tmp/bin/psst-bin" <<'FAKE'
#!/bin/sh
case "$*" in
  --setup) echo "SETUP OUTPUT"; exit 0 ;;
  *boom*) echo "psst: simulated failure" >&2; exit 3 ;;
esac
echo "echo hello from psst"
FAKE
chmod +x "$tmp/bin/psst-bin"

# Interactive session setup: ^T writes the current edit buffer to a file we can read.
cat > "$tmp/rc" <<EOF2
PS1='READY> '
source "$root/shell/psst.zsh"
report() { print -r -- "\$BUFFER" > "$tmp/buffer" }
zle -N report
bindkey '^T' report
EOF2

# Read pty output until it matches the glob $1 (up to ~10s). Returns 1 on timeout.
typeset acc=
wait_for() {
  local chunk i
  for i in {1..100}; do
    while zpty -r -t z chunk 2>/dev/null; do acc+=$chunk; done
    [[ $acc == $~1 ]] && return 0
    sleep 0.1
  done
  return 1
}

# Press ^T and return what the buffer held.
buffer_now() {
  rm -f "$tmp/buffer"
  zpty -w -n z $'\x14'
  local i
  for i in {1..50}; do [[ -f $tmp/buffer ]] && break; sleep 0.1; done
  [[ -f $tmp/buffer ]] && print -r -- "$(<"$tmp/buffer")" || print -r -- "<no buffer file>"
}

fail() { print "FAIL: $1"; exit 1 }

# (exported rather than passed through `env`: zpty re-splits its arguments on spaces)
export PATH="$tmp/bin:$PATH"
zpty z zsh -f -i
zpty -w z "source $tmp/rc"
wait_for '*READY*' || fail "shell never showed its prompt (output: ${(q+)acc})"

# 1) success: command lands in the buffer, and was not executed
acc=
zpty -w z 'psst list things'
wait_for '*READY> *' || fail "no prompt after psst"
got=$(buffer_now)
[[ $got == "echo hello from psst" ]] || fail "expected preloaded command, buffer was: $got"
[[ $acc != *$'\nhello from psst'* ]] || fail "command appears to have been executed"

# 2) failure: nothing is preloaded
zpty -w -n z $'\x15'   # ^U clear the line
acc=
zpty -w z 'psst boom'
wait_for '*READY> *' || fail "no prompt after failing psst"
got=$(buffer_now)
[[ -z $got ]] || fail "failed psst must not preload anything, buffer was: $got"

# 3) flags (--setup, --config, --help) show their output instead of preloading it
zpty -w -n z $'\x15'
acc=
zpty -w z 'psst --setup'
wait_for '*SETUP OUTPUT*READY> *' || fail "psst --setup output was not shown (output: ${(q+)acc})"
got=$(buffer_now)
[[ -z $got ]] || fail "psst --setup must not preload its output, buffer was: $got"

print "PASS: zsh integration preloads the command, leaves the buffer empty on failure, and passes flags through"
