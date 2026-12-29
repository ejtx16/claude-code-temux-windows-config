#!/usr/bin/env bash
# WSL provisioning (root half): DNS fix, packages, user account.
# __WSL_USER__ is substituted by bootstrap-windows.ps1 (defaults to your Windows
# account name). Normally invoked by bootstrap — not by hand. To run manually,
# replace __WSL_USER__ first, then:
#   cmd /c "wsl -d Ubuntu-24.04 -u root bash < provision-root.sh"

set -euo pipefail

WSL_USER="__WSL_USER__"

# --- DNS fix ---
# WSL2's generated /etc/resolv.conf points at the NAT gateway (172.x.x.x),
# which many Windows firewalls block. Symptom: `apt-get update` fails with
# "Temporary failure resolving 'archive.ubuntu.com'" while raw IP traffic works.
# Fix: pin public resolvers and stop WSL from regenerating the file.
if ! getent hosts archive.ubuntu.com >/dev/null 2>&1; then
  grep -q generateResolvConf /etc/wsl.conf 2>/dev/null || \
    printf '\n[network]\ngenerateResolvConf=false\n' >> /etc/wsl.conf
  rm -f /etc/resolv.conf
  printf 'nameserver 1.1.1.1\nnameserver 8.8.8.8\n' > /etc/resolv.conf
  getent hosts archive.ubuntu.com >/dev/null && echo "DNS: fixed (static resolvers)"
else
  echo "DNS: OK"
fi

# --- packages ---
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq tmux zsh curl git gcc libc6-dev >/dev/null
echo "packages: $(tmux -V), $(zsh --version)"

# --- user account (passwordless, sudo, zsh login shell) ---
if ! id "$WSL_USER" >/dev/null 2>&1; then
  useradd -m -s /usr/bin/zsh -G sudo "$WSL_USER"
  passwd -d "$WSL_USER" >/dev/null
  echo "user: created $WSL_USER"
else
  chsh -s /usr/bin/zsh "$WSL_USER"
  echo "user: $WSL_USER exists"
fi

# --- default user + systemd (applied after `wsl --terminate`) ---
if ! grep -q '^\[user\]' /etc/wsl.conf 2>/dev/null; then
  printf '\n[user]\ndefault=%s\n\n[boot]\nsystemd=true\n' "$WSL_USER" >> /etc/wsl.conf
fi
echo "root provisioning done"
