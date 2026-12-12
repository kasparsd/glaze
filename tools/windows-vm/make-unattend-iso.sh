#!/usr/bin/env bash
# Build the unattended-install ISO for the Glaze Windows development VM.
#
#   tools/windows-vm/make-unattend-iso.sh <Windows-11-arm64.iso>
#
# Writes tools/windows-vm/.build/glaze-unattend.iso (git-ignored) with autounattend.xml, the first
# sign-in script, the Mac's SSH public key and the UTM guest tools installer, taken from
# .build/utm-guest-tools.iso (https://getutm.app/downloads/utm-guest-tools-latest.iso). Only the
# installer is copied: that ISO has an Autounattend.xml of its own, which Windows setup could pick
# up instead of ours if both were attached. The SSH key (~/.ssh/glaze-win-vm) and the VM
# account's password (.build/password) are created on first run and never leave this Mac, apart
# from going into the VM.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
build="$here/.build"
win_iso="${1:?usage: $0 <Windows-11-arm64.iso>}"
user="${GLAZE_VM_USER:-glaze}"
key="$HOME/.ssh/glaze-win-vm"

mkdir -p "$build"

# Language and the Pro image index, read from the ISO's install.wim.
mnt="$(mktemp -d)"
trap 'hdiutil detach "$mnt" >/dev/null 2>&1 || true; rmdir "$mnt" 2>/dev/null || true' EXIT
hdiutil attach -readonly -nobrowse -mountpoint "$mnt" "$win_iso" >/dev/null
read -r lang index < <(python3 - "$mnt/sources/install.wim" <<'EOF'
import re, struct, sys
with open(sys.argv[1], "rb") as fh:
    h = fh.read(208)
    size = int.from_bytes(h[0x48:0x4F], "little")
    off = struct.unpack("<Q", h[0x50:0x58])[0]
    fh.seek(off)
    xml = fh.read(size).decode("utf-16-le", errors="ignore")
pro = None
lang = "en-US"
for blk in re.findall(r"<IMAGE INDEX=.*?</IMAGE>", xml, re.S):
    if re.search(r"<EDITIONID>Professional</EDITIONID>", blk):
        pro = re.search(r'INDEX="(\d+)"', blk).group(1)
        lang = re.search(r"<DEFAULT>(.*?)</DEFAULT>", blk).group(1)
if not pro:
    sys.exit("no Windows 11 Pro image in this ISO")
print(lang, pro)
EOF
)
echo "Windows image: Pro, index $index, language $lang"

[ -f "$key" ] || ssh-keygen -q -t ed25519 -N '' -C 'glaze-win-vm' -f "$key"
[ -f "$build/password" ] || { umask 077; openssl rand -base64 18 | tr -d '/+=' > "$build/password"; }
password="$(cat "$build/password")"

stage="$build/unattend"
rm -rf "$stage"
mkdir -p "$stage"
sed -e "s|@LANG@|$lang|g" -e "s|@IMAGE_INDEX@|$index|g" -e "s|@USER@|$user|g" -e "s|@PASSWORD@|$password|g" \
    "$here/autounattend.xml.in" > "$stage/autounattend.xml"
cp "$here/glaze-setup.ps1" "$stage/glaze-setup.ps1"
cp "$key.pub" "$stage/glaze-authorized_keys"

tools_iso="$build/utm-guest-tools.iso"
[ -f "$tools_iso" ] || { echo "missing $tools_iso (download utm-guest-tools-latest.iso there)" >&2; exit 1; }
tmnt="$(mktemp -d)"
hdiutil attach -readonly -nobrowse -mountpoint "$tmnt" "$tools_iso" >/dev/null
cp "$tmnt"/utm-guest-tools-*.exe "$stage/"
hdiutil detach "$tmnt" >/dev/null; rmdir "$tmnt"

rm -f "$build/glaze-unattend.iso"
hdiutil makehybrid -quiet -iso -joliet -default-volume-name GLAZEUNATTEND -o "$build/glaze-unattend.iso" "$stage"
rm -rf "$stage"
echo "Wrote $build/glaze-unattend.iso"
