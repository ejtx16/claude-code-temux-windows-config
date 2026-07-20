#!/usr/bin/env bash
# WSL provisioning (user half): Claude Code install, credentials, config links.
# __REPO__ and __WINHOME__ are placeholders substituted by bootstrap-windows.ps1.
# Manual run: replace them first, then (using your WSL username):
#   cmd /c "wsl -d Ubuntu-24.04 -u <youruser> bash < provision-user.sh"

set -euo pipefail

REPO="__REPO__"        # this setup folder, as a /mnt/c/... path
WINHOME="__WINHOME__"  # Windows user profile, as a /mnt/c/... path

say() { printf '\xe2\x9c\x93 %s\n' "$*"; }

[ -f "$REPO/tmux.conf" ] || { echo "setup folder not found at $REPO" >&2; exit 1; }

# --- Claude Code (native Linux build) ---
export PATH="$HOME/.local/bin:$PATH"
if ! command -v claude >/dev/null 2>&1; then
  curl -fsSL https://claude.ai/install.sh | bash >/dev/null
  say "Claude Code installed"
fi
say "claude $(claude --version 2>/dev/null | head -1)"

# --- reuse Windows Claude Code login (skip re-auth in WSL) ---
mkdir -p "$HOME/.claude"
if [ -f "$WINHOME/.claude/.credentials.json" ] && [ ! -f "$HOME/.claude/.credentials.json" ]; then
  cp "$WINHOME/.claude/.credentials.json" "$HOME/.claude/.credentials.json"
  chmod 600 "$HOME/.claude/.credentials.json"
  say "credentials copied from Windows"
fi

# --- tmux.conf ---
ln -sfn "$REPO/tmux.conf" "$HOME/.tmux.conf"
say "~/.tmux.conf -> $REPO/tmux.conf"

# --- clipboard shim at the stable path tmux.conf references ---
mkdir -p "$HOME/.claude/bin"
ln -sfn "$REPO/bin/clip" "$HOME/.claude/bin/clip"
say "~/.claude/bin/clip -> $REPO/bin/clip"

# --- ~/.zshenv: PATH for non-interactive zsh ---
# tmux panes run `zsh -c 'claude; exec zsh'`; non-interactive zsh skips .zshrc,
# so claude's install dir must be exported here or panes can't find it.
grep -q '\.local/bin' "$HOME/.zshenv" 2>/dev/null || \
  echo 'export PATH="$HOME/.local/bin:$PATH"' >> "$HOME/.zshenv"
say "~/.zshenv exports PATH"

# --- ~/.zshrc: t launcher + Ctrl-S guard ---
touch "$HOME/.zshrc"
if ! grep -Fq 'agentic-config' "$HOME/.zshrc"; then
  cat >> "$HOME/.zshrc" <<EOF

# agentic-config (tmux/shell helpers)
export PATH="\$HOME/.local/bin:\$PATH"
source "$REPO/shell.zsh"  # agentic-config
EOF
fi
say "~/.zshrc sources shell.zsh"

# --- verify (separate -L socket: never touches a running tmux server) ---
tmux -L provsock -f "$HOME/.tmux.conf" new-session -d -s provtest
sleep 0.5
echo "tmux config: $(tmux -L provsock display-message -p '#{config_files}')"
tmux -L provsock kill-server 2>/dev/null || true
zsh -ic 'type t' 2>/dev/null
echo "user provisioning done"
