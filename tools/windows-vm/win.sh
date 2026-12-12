#!/usr/bin/env bash
# Talk to the Glaze Windows development VM from the Mac.
#
#   tools/windows-vm/win.sh ip            the VM's address (UTM guest agent, cached)
#   tools/windows-vm/win.sh ssh [cmd…]    a PowerShell session, or one command
#   tools/windows-vm/win.sh sync          copy this checkout (tracked + untracked, not ignored) to C:\glaze
#   tools/windows-vm/win.sh run <cmd…>    sync, then run a command in C:\glaze
#   tools/windows-vm/win.sh fetch <remote> <local>   copy a file or folder back from the VM
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
build="$here/.build"
name="${GLAZE_VM_NAME:-Glaze Windows}"
user="${GLAZE_VM_USER:-glaze}"
key="$HOME/.ssh/glaze-win-vm"
remote_dir='C:\glaze'

vm_ip() {
    local ip
    ip="$(utmctl ip-address "$name" 2>/dev/null | grep -E '^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$' | head -1 || true)"
    if [ -n "$ip" ]; then
        mkdir -p "$build"; echo "$ip" > "$build/ip"
    elif [ -f "$build/ip" ]; then
        ip="$(cat "$build/ip")"
    fi
    [ -n "$ip" ] || { echo "No address for \"$name\": is it running with the guest tools installed?" >&2; exit 1; }
    echo "$ip"
}

ssh_opts=(-i "$key" -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new
          -o UserKnownHostsFile="$build/known_hosts" -o ConnectTimeout=10 -o LogLevel=ERROR)

vm_ssh() { ssh "${ssh_opts[@]}" "$user@$(vm_ip)" "$@"; }

vm_sync() {
    local tarball="$build/sync.tar.gz"
    mkdir -p "$build"
    (cd "$repo" && git ls-files -co --exclude-standard -z | tar --null -czf "$tarball" -T -)
    scp -q "${ssh_opts[@]}" "$tarball" "$user@$(vm_ip):glaze-sync.tar.gz"
    vm_ssh "New-Item -ItemType Directory -Force -Path '$remote_dir' | Out-Null; tar -xzf \$HOME\\glaze-sync.tar.gz -C '$remote_dir'; Remove-Item \$HOME\\glaze-sync.tar.gz"
    rm -f "$tarball"
}

case "${1:-}" in
    ip) vm_ip ;;
    ssh) shift; vm_ssh "$@" ;;
    sync) vm_sync; echo "Synced to $remote_dir" ;;
    run) shift; vm_sync; vm_ssh "Set-Location '$remote_dir'; $*" ;;
    fetch) scp -r -q "${ssh_opts[@]}" "$user@$(vm_ip):${2:?remote path}" "${3:?local path}" ;;
    *) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 1 ;;
esac
