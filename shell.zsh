# agentic-config shell pieces
# Source of truth: this repo's shell.zsh
# Sourced from ~/.zshrc by provision-user.sh

# Prevent Ctrl-S / Ctrl-Q from freezing the terminal
stty -ixon 2>/dev/null

# 4-pane Claude workspace in the current working directory
#   pane 0,1: default effort
#   pane 2:   CLAUDE_CODE_EFFORT_LEVEL=medium
#   pane 3:   CLAUDE_CODE_EFFORT_LEVEL=low
# Each invocation creates a fresh session (unique name per call).
t() {
  local dir="$PWD"
  # Always fresh: unique session name per invocation (basename + timestamp).
  local session="cwork-$(basename "$dir")-$$-$(date +%s)"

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
       'claude; exec zsh')
  p_bl=$(tmux split-window -h -t "$p_tl" -c "$dir" -e CLAUDE_CODE_EFFORT_LEVEL=medium -P -F '#{pane_id}' \
       'claude; exec zsh')
  p_tr=$(tmux split-window -v -t "$p_tl" -c "$dir"                                      -P -F '#{pane_id}' \
       'claude; exec zsh')
  p_br=$(tmux split-window -v -t "$p_bl" -c "$dir" -e CLAUDE_CODE_EFFORT_LEVEL=low     -P -F '#{pane_id}' \
       'claude; exec zsh')
  tmux select-layout -t "$session:0" tiled
  tmux select-pane -t "$p_tl"

  if [ -n "$TMUX" ]; then
    tmux switch-client -t "$session"
  else
    tmux attach -t "$session"
  fi
}

alias cwork=t
