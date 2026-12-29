#!/usr/bin/env bash
# Post-install health check.
#   macOS or Linux:  ./verify.sh
#   Windows:         wsl bash < verify.sh   (uses the distro default user)
set -uo pipefail
export PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
pass=0; fail=0
chk() { if eval "$2" >/dev/null 2>&1; then echo "PASS  $1"; pass=$((pass+1)); else echo "FAIL  $1"; fail=$((fail+1)); fi; }

chk "tmux installed"          'tmux -V'
chk "zsh installed"           'zsh --version'
chk "git installed"           'git --version'
chk "claude installed"        'claude --version'
chk "trio installed"          'trio --version'
# macOS keeps the login in the Keychain, so there is no file to look for there.
[ "$(uname)" = Darwin ] || \
chk "claude logged in"        'test -f "$HOME/.claude/.credentials.json"'
chk "~/.tmux.conf linked"     'test -L "$HOME/.tmux.conf" && test -f "$HOME/.tmux.conf"'
chk "clip shim linked"        'test -x "$HOME/.claude/bin/clip"'
chk "t launcher defined"      'zsh -ic "type t" </dev/null'
chk "status line works"       'echo "{}" | trio _status | grep -q context'
chk "claude.ai reachable"     'curl -sS -o /dev/null --max-time 10 https://claude.ai'
chk "clipboard works"         'printf verify-clip-ok | "$HOME/.claude/bin/clip"'
# separate -L socket: never touches the user's real tmux server/sessions
chk "tmux config loads clean" 'tmux -L verifysock -f "$HOME/.tmux.conf" new-session -d -s vtest && sleep 0.3 && tmux -L verifysock has-session -t vtest; rc=$?; tmux -L verifysock kill-server 2>/dev/null; test $rc -eq 0'

echo "----"
echo "$pass passed, $fail failed"
exit "$fail"
