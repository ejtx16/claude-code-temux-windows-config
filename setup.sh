#!/usr/bin/env bash
# One-command setup for the Claude Code tmux workspace. Safe to run again.
#
#   macOS or Linux:  ./setup.sh
#   Windows:         run bootstrap-windows.ps1, which runs this inside WSL
#
# It installs tmux, Claude Code and trio if they are missing, then links the
# config in this folder into your home folder. Files it would replace are kept
# as <name>.backup.

set -euo pipefail

say() { printf '\xe2\x9c\x93 %s\n' "$*"; }
die() { echo "setup: $*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

# Links $2 to $1, keeping a real file that was there before.
link() {
  if [ -e "$2" ] && [ ! -L "$2" ]; then
    [ -e "$2.backup" ] && die "$2 and $2.backup both exist. Move one of them, then run this again"
    mv "$2" "$2.backup"
    say "kept your old $2 as $2.backup"
  fi
  ln -sfn "$1" "$2"
  say "$2 -> $1"
}

install_packages() {
  if [ "$(uname)" = Darwin ]; then
    if ! have brew; then
      for b in /opt/homebrew/bin/brew /usr/local/bin/brew; do
        if [ -x "$b" ]; then eval "$("$b" shellenv)"; fi
      done
    fi
    if ! have brew; then
      echo "Installing Homebrew. It asks for your Mac password."
      /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
      if [ -x /opt/homebrew/bin/brew ]; then eval "$(/opt/homebrew/bin/brew shellenv)"; else eval "$(/usr/local/bin/brew shellenv)"; fi
    fi
    have tmux || brew install tmux
  elif ! { have tmux && have zsh && have git && have curl && have cc; }; then
    have apt-get || die "install tmux, zsh, git, curl and a C compiler, then run this again"
    echo "Installing packages. This may ask for your password."
    sudo apt-get update -qq
    sudo apt-get install -y -qq tmux zsh git curl gcc libc6-dev >/dev/null
  fi
  say "$(tmux -V), $(zsh --version | cut -d' ' -f1-2)"
}

install_claude() {
  if ! have claude; then
    curl -fsSL https://claude.ai/install.sh | bash >/dev/null
    say "Claude Code installed"
  fi
  say "claude $(claude --version 2>/dev/null | head -1)"

  # On Windows, reuse the login from Windows so WSL doesn't ask again.
  mkdir -p "$HOME/.claude/bin"
  if [ -n "${WINHOME:-}" ] && [ -f "$WINHOME/.claude/.credentials.json" ] && [ ! -f "$HOME/.claude/.credentials.json" ]; then
    cp "$WINHOME/.claude/.credentials.json" "$HOME/.claude/.credentials.json"
    chmod 600 "$HOME/.claude/.credentials.json"
    say "credentials copied from Windows"
  fi
}

# True when cargo is there and is at least 1.89, which trio needs.
rust_ok() {
  have cargo || return 1
  local v
  v=$(cargo --version 2>/dev/null | cut -d' ' -f2) || return 1
  [ "$(echo "$v" | cut -d. -f1)" -gt 1 ] || [ "$(echo "$v" | cut -d. -f2)" -ge 89 ]
}

install_trio() {
  export PATH="$HOME/.cargo/bin:$PATH"
  if ! rust_ok; then
    if have rustup; then
      rustup toolchain install stable --profile minimal
    else
      echo "Installing Rust, to build trio..."
      curl -fsSL https://static.rust-lang.org/rustup/rustup-init.sh | sh -s -- -y -q --profile minimal --no-modify-path >/dev/null
    fi
    export RUSTUP_TOOLCHAIN=stable
    rust_ok || die "Rust 1.89 or newer is needed. See https://rustup.rs"
  fi
  # Build outside this folder: it may be on a slow Windows drive.
  CARGO_TARGET_DIR="$HOME/.cache/trio-build" cargo install --quiet --locked --force --path "$SETUP_DIR/trio" --root "$HOME/.local"
  say "$("$HOME/.local/bin/trio" --version)"
}

link_config() {
  link "$SETUP_DIR/tmux.conf" "$HOME/.tmux.conf"
  link "$SETUP_DIR/bin/clip" "$HOME/.claude/bin/clip"

  # tmux panes run `zsh -c 'claude; exec zsh'`; non-interactive zsh skips .zshrc,
  # so claude's folder has to be on PATH from .zshenv or panes can't find it.
  grep -q '\.local/bin' "$HOME/.zshenv" 2>/dev/null ||
    echo 'export PATH="$HOME/.local/bin:$PATH"' >> "$HOME/.zshenv"
  say "~/.zshenv exports PATH"

  touch "$HOME/.zshrc"
  if ! grep -Fq "$SETUP_DIR/shell.zsh" "$HOME/.zshrc"; then
    cat >> "$HOME/.zshrc" <<EOF

# trio (tmux/shell helpers)
export PATH="\$HOME/.local/bin:\$PATH"
source "$SETUP_DIR/shell.zsh"  # trio
EOF
  fi
  say "~/.zshrc sources shell.zsh"
}

# In a function so bash reads the whole file first: on Windows it arrives on
# stdin, which the installers below would otherwise read from.
main() {
  if [ -z "${SETUP_DIR:-}" ]; then
    SETUP_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
  fi
  [ -f "$SETUP_DIR/tmux.conf" ] || die "setup folder not found at $SETUP_DIR"
  export PATH="$HOME/.local/bin:$PATH"

  install_packages
  install_claude
  install_trio
  link_config

  if [ -z "${WINHOME:-}" ]; then
    echo
    bash "$SETUP_DIR/verify.sh" || true
    echo
    echo "Done. Open a new terminal, cd to a project and run: t"
  fi
}

main "$@"
