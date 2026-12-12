#!/usr/bin/env bash
# Talk to the Glaze Windows development VM from the Mac.
#
#   tools/windows-vm/win.sh ip            the VM's address (UTM guest agent, cached)
#   tools/windows-vm/win.sh ssh [cmd…]    a PowerShell session, or one command
#   tools/windows-vm/win.sh sync          copy this checkout (tracked + untracked, not ignored) to C:\glaze
#   tools/windows-vm/win.sh run <cmd…>    sync, then run a command in C:\glaze
#   tools/windows-vm/win.sh fetch <remote> <local>   copy a file or folder back from the VM
#   tools/windows-vm/win.sh provision     install the developer tools (provision.ps1); safe to repeat
#   tools/windows-vm/win.sh desktop <cmd…>   run a command in the signed-in desktop session (GUI apps)
#   tools/windows-vm/win.sh screenshot <local.png>   capture the VM's screen
#   tools/windows-vm/win.sh appshot <exe> '<args>' <local.png> [seconds]
#                                         start a GUI app, capture the screen, stop it; one at a time
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
build="$here/.build"
name="${GLAZE_VM_NAME:-Glaze Windows}"
user="${GLAZE_VM_USER:-glaze}"
key="$HOME/.ssh/glaze-win-vm"
remote_dir="${GLAZE_VM_DIR:-C:\\glaze}"   # GLAZE_VM_DIR gives a parallel agent its own copy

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
    # One sync at a time (parallel agents share C:\glaze): a lock directory, released on exit.
    local tarball remote
    mkdir -p "$build"
    until mkdir "$build/sync.lock" 2>/dev/null; do sleep 1; done
    tarball="$(mktemp "$build/sync.XXXXXX")"
    trap "rm -f '$tarball'; rmdir '$build/sync.lock' 2>/dev/null || true" EXIT
    remote="glaze-sync-$(basename "$tarball").tar.gz"
    # Tracked files deleted in the working tree are skipped, not an error.
    (cd "$repo" && git ls-files -co --exclude-standard -z | perl -0ne 'chomp; print "$_\0" if -e' | COPYFILE_DISABLE=1 tar --no-mac-metadata --null -czf "$tarball" -T -)
    scp -q "${ssh_opts[@]}" "$tarball" "$user@$(vm_ip):$remote"
    vm_ssh "New-Item -ItemType Directory -Force -Path '$remote_dir' | Out-Null; tar -xzf \$HOME\\$remote -C '$remote_dir'; Remove-Item \$HOME\\$remote"
    rm -f "$tarball"
}

case "${1:-}" in
    ip) vm_ip ;;
    ssh) shift; vm_ssh "$@" ;;
    sync) vm_sync; echo "Synced to $remote_dir" ;;
    run) shift; vm_sync; vm_ssh "Set-Location '$remote_dir'; $*" ;;
    desktop)
        shift
        scp -q "${ssh_opts[@]}" "$here/desktop.ps1" "$user@$(vm_ip):glaze-desktop.ps1"
        cmd="$*"
        vm_ssh "powershell -NoProfile -ExecutionPolicy Bypass -File \$HOME\glaze-desktop.ps1 -Command '${cmd//\'/\'\'}'" ;;
    screenshot)
        out="${2:?usage: win.sh screenshot <local.png>}"
        shot="glaze-shot-$$.png"
        scp -q "${ssh_opts[@]}" "$here/desktop.ps1" "$user@$(vm_ip):glaze-desktop.ps1"
        vm_ssh "powershell -NoProfile -ExecutionPolicy Bypass -File \$HOME\glaze-desktop.ps1 -Screenshot \$HOME\\$shot"
        scp -q "${ssh_opts[@]}" "$user@$(vm_ip):$shot" "$out"
        vm_ssh "Remove-Item \$HOME\\$shot" ;;
    appshot)
        # The desktop is shared: hold a lock from start to stop so parallel agents don't capture
        # each other's windows.
        exe="${2:?usage: win.sh appshot <exe> '<args>' <local.png> [seconds]}"; args="${3:-}"
        out="${4:?usage: win.sh appshot <exe> '<args>' <local.png> [seconds]}"; wait="${5:-5}"
        proc="$(basename "${exe//\\//}" .exe)"
        mkdir -p "$build"
        until mkdir "$build/desktop.lock" 2>/dev/null; do sleep 0.2; done
        trap 'rmdir "$build/desktop.lock" 2>/dev/null || true' EXIT
        vm_ssh "Stop-Process -Name '$proc' -ErrorAction SilentlyContinue" || true
        "$0" desktop "Start-Process '$exe' -ArgumentList '$args'"
        sleep "$wait"
        "$0" screenshot "$out"
        vm_ssh "Stop-Process -Name '$proc' -ErrorAction SilentlyContinue" || true ;;
    provision)
        scp -q "${ssh_opts[@]}" "$here/provision.ps1" "$user@$(vm_ip):glaze-provision.ps1"
        vm_ssh 'powershell -NoProfile -ExecutionPolicy Bypass -File $HOME\glaze-provision.ps1' ;;
    fetch) scp -r -q "${ssh_opts[@]}" "$user@$(vm_ip):${2:?remote path}" "${3:?local path}" ;;
    *) sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'; exit 1 ;;
esac
