# trio shell pieces
# Source of truth: this repo's shell.zsh
# Sourced from ~/.zshrc by setup.sh

# Prevent Ctrl-S / Ctrl-Q from freezing the terminal
stty -ixon 2>/dev/null

# Older versions made cwork an alias, which would break the function below.
unalias t cwork 2>/dev/null

# t: the 4-pane Claude workspace for this project.
#   In a git repo: trio, with a worktree per pane and the /t: commands.
#     Run it again to come back to the same panes.
#   Anywhere else: four plain Claude panes (same as cwork).
#   With words after it: t stop, t clean, t check, t worktrees off, t new <name>
t() {
  if ! command -v trio >/dev/null 2>&1; then
    echo "t: trio is not installed, so this opens plain panes. Run setup.sh to add it." >&2
  elif [ $# -gt 0 ] || git rev-parse --show-toplevel >/dev/null 2>&1; then
    trio "$@"
    return
  fi
  cwork
}

# cwork: four plain Claude panes in the current folder, with no worktrees.
#   pane 0,1: default effort
#   pane 2:   CLAUDE_CODE_EFFORT_LEVEL=medium
#   pane 3:   CLAUDE_CODE_EFFORT_LEVEL=low
# Each invocation creates a fresh session (unique name per call).
cwork() {
  local dir="$PWD"
  # Always fresh: unique session name per invocation (basename + timestamp).
  local session="cwork-$(basename "$dir")-$$-$(date +%s)"

  # Same status line and colors as trio's panes.
  local looks run='claude; exec zsh'
  if looks=$(trio _looks 2>/dev/null); then
    run="claude --settings ${(qq)looks}; exec zsh"
    # Inside tmux, Claude Code uses 256 colors unless told the terminal can do more.
    if [[ $COLORTERM == (truecolor|24bit) || -n $WT_SESSION ]]; then
      run="CLAUDE_CODE_TMUX_TRUECOLOR=1 $run"
    fi
  fi

  # Launch claude as each pane's argv (not via send-keys) so we don't race
  # against .zshrc sourcing / instant-prompt plugins. `exec zsh` keeps the
  # pane alive with a shell prompt after claude exits.
  # Variables are named for where each pane lands AFTER `select-layout tiled`;
  # split order is not final pane index (the -h split ends up at index 2):
  #   index 0 = top-left     (default effort)
  #   index 1 = top-right    (default effort)
  #   index 2 = bottom-left  (medium)
  #   index 3 = bottom-right (low)
  local p_tl p_tr p_bl p_br
  p_tl=$(tmux new-session  -d  -s "$session" -c "$dir" -n claude -P -F '#{pane_id}' \
       "$run")
  p_bl=$(tmux split-window -h -t "$p_tl" -c "$dir" -e CLAUDE_CODE_EFFORT_LEVEL=medium -P -F '#{pane_id}' \
       "$run")
  p_tr=$(tmux split-window -v -t "$p_tl" -c "$dir"                                      -P -F '#{pane_id}' \
       "$run")
  p_br=$(tmux split-window -v -t "$p_bl" -c "$dir" -e CLAUDE_CODE_EFFORT_LEVEL=low     -P -F '#{pane_id}' \
       "$run")
  # Target the pane id, not $session: tmux rewrites "." and ":" in session names
  # (my.app -> my_app), so the name we asked for may not exist.
  tmux select-layout -t "$p_tl" tiled
  tmux select-pane -t "$p_tl"

  if [ -n "$TMUX" ]; then
    tmux switch-client -t "$p_tl"
  else
    tmux attach -t "$p_tl"
  fi
}
