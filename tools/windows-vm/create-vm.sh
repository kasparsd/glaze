#!/usr/bin/env bash
# Create and start the Glaze Windows development VM in UTM (Apple silicon, Windows 11 arm64).
#
#   tools/windows-vm/create-vm.sh <Windows-11-arm64.iso>
#
# Needs .build/glaze-unattend.iso (make-unattend-iso.sh, which also bundles the UTM guest tools).
# Windows installs itself, signs in, installs the guest tools and the OpenSSH server; that takes
# about 30 minutes. Then run tools/windows-vm/win.sh ip. The display has to be given explicitly:
# a VM made by AppleScript has none, and Windows setup then has nowhere to show the boot prompt.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
build="$here/.build"
win_iso="$(cd "$(dirname "${1:?usage: $0 <Windows-11-arm64.iso>}")" && pwd)/$(basename "$1")"
name="${GLAZE_VM_NAME:-Glaze Windows}"
memory_mb="${GLAZE_VM_MEMORY_MB:-6144}"
cores="${GLAZE_VM_CORES:-4}"
disk_mb="${GLAZE_VM_DISK_MB:-81920}"   # grows on demand up to this size

for f in "$build/glaze-unattend.iso" "$win_iso"; do
    [ -f "$f" ] || { echo "missing: $f" >&2; exit 1; }
done
if utmctl status "$name" >/dev/null 2>&1; then
    echo "A VM named \"$name\" already exists; delete it in UTM first or set GLAZE_VM_NAME." >&2
    exit 1
fi

osascript - "$name" "$memory_mb" "$cores" "$disk_mb" "$win_iso" "$build/glaze-unattend.iso" <<'EOF'
on run argv
    set {vmName, mem, cores, diskMb, winIso, unattendIso} to argv
    tell application "UTM"
        set vm to make new virtual machine with properties {backend:qemu, configuration:{name:vmName, architecture:"aarch64", memory:(mem as integer), cpu cores:(cores as integer), hypervisor:true, uefi:true, tpm:true, drives:{{removable:true, interface:USB, source:(POSIX file winIso)}, {removable:true, interface:USB, source:(POSIX file unattendIso)}, {interface:NVMe, guest size:(diskMb as integer)}}, network interfaces:{{mode:shared, hardware:"virtio-net-pci"}}, displays:{{hardware:"virtio-ramfb", dynamic resolution:true}}}}
    end tell
end run
EOF
echo "Created \"$name\"; starting it."

utmctl start "$name"
# The Windows ISO waits a few seconds for "Press any key to boot from CD or DVD"; press it.
osascript - "$name" <<'EOF'
on run argv
    tell application "UTM"
        set vm to virtual machine named (item 1 of argv)
        repeat 12 times
            input keystroke vm text " "
            delay 0.5
        end repeat
    end tell
end run
EOF
echo "Windows setup is running unattended. Follow it in the UTM window; when it has signed in,"
echo "C:\\glaze-setup.log shows the guest tools and OpenSSH steps."
