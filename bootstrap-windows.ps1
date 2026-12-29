# bootstrap-windows.ps1 — one-shot installer for the Claude Code tmux workspace on Windows.
#
# What it does (idempotent — safe to re-run):
#   1. Installs the Ubuntu-24.04 WSL distro (if missing) and sets it as default
#   2. Root provisioning: DNS fix, packages (tmux, zsh, git, a C linker), user account
#   3. setup.sh, the same script macOS uses: Claude Code, trio, config symlinks
#   4. Verifies tmux + claude + clipboard
#
# Run from this folder in PowerShell:
#   powershell -ExecutionPolicy Bypass -File .\bootstrap-windows.ps1
#   powershell -ExecutionPolicy Bypass -File .\bootstrap-windows.ps1 -WslUser myname -Distro Ubuntu-24.04
#
# The WSL Linux username defaults to your Windows account name (sanitized to a
# valid Linux name); pass -WslUser to override. Nothing here is machine-specific.
#
# Provisioning scripts are piped via stdin (cmd /c "... < file") because
# wsl.exe re-parses its argument list and mangles quoted paths with spaces.

param(
    [string]$WslUser,
    [string]$Distro = 'Ubuntu-24.04'
)

$ErrorActionPreference = 'Stop'

# Derive the WSL username from the Windows account when not supplied.
# Linux usernames allow only lowercase alphanumerics here; fall back to 'claude'.
if (-not $WslUser) {
    $WslUser = ($env:USERNAME -replace '[^a-zA-Z0-9]', '').ToLower()
    if (-not $WslUser) { $WslUser = 'claude' }
}
$distro = $Distro
$user   = $WslUser

$here = $PSScriptRoot
# C:\Users\Foo\Desktop\claude-tmux-setup -> /mnt/c/Users/Foo/Desktop/claude-tmux-setup
function To-WslPath([string]$winPath) {
    $drive = $winPath.Substring(0, 1).ToLower()
    $rest  = $winPath.Substring(2).Replace('\', '/')
    return "/mnt/$drive$rest"
}
$repoWsl    = To-WslPath $here
$winHomeWsl = To-WslPath $env:USERPROFILE

Write-Host "== setup folder: $here"
Write-Host "== WSL path:     $repoWsl"
Write-Host "== WSL user:     $user"

# --- 1. distro ---
wsl -d $distro -e true 2>$null
if ($LASTEXITCODE -ne 0) {
    Write-Host "== installing $distro (this downloads ~1 GB)..."
    wsl --install $distro --no-launch
    if ($LASTEXITCODE -ne 0) { throw "wsl --install failed" }
} else {
    Write-Host "== $distro already installed"
}
wsl --set-default $distro | Out-Null

# --- 2. root provisioning (DNS, packages, user) ---
# Rendered like the user step: __WSL_USER__ is substituted so the created Linux
# account matches the chosen username.
Write-Host "== root provisioning..."
$rootTemplate = Get-Content -Raw "$here\provision-root.sh"
$rootRendered = $rootTemplate.Replace('__WSL_USER__', $user)
$rootTmp      = Join-Path $env:TEMP 'provision-root.rendered.sh'
[System.IO.File]::WriteAllText($rootTmp, $rootRendered.Replace("`r`n", "`n"))
cmd /c "wsl -d $distro -u root bash < ""$rootTmp"""
$rootRc = $LASTEXITCODE
Remove-Item $rootTmp -Force
if ($rootRc -ne 0) { throw "root provisioning failed" }

# restart distro so wsl.conf (default user, systemd) takes effect
wsl --terminate $distro 2>$null | Out-Null

# --- 3. user provisioning (claude, trio, credentials, config links) ---
Write-Host "== user provisioning..."
# setup.sh arrives on stdin, so tell it where this folder and the Windows home are.
function Quote-Sh([string]$s) { return "'" + $s.Replace("'", "'\''") + "'" }
$vars      = "export SETUP_DIR=$(Quote-Sh $repoWsl) WINHOME=$(Quote-Sh $winHomeWsl)`n"
$rendered  = $vars + (Get-Content -Raw -Encoding UTF8 "$here\setup.sh")
$tmp       = Join-Path $env:TEMP 'setup.rendered.sh'
[System.IO.File]::WriteAllText($tmp, $rendered.Replace("`r`n", "`n"))
cmd /c "wsl -d $distro -u $user bash < ""$tmp"""
if ($LASTEXITCODE -ne 0) { throw "user provisioning failed" }
Remove-Item $tmp -Force

# --- 4. verify ---
Write-Host "== verifying..."
cmd /c "wsl -d $distro -u $user bash < ""$here\verify.sh"""

Write-Host ""
Write-Host "Done. Open a terminal, run: wsl"
Write-Host "Then cd to a project and run: t"
