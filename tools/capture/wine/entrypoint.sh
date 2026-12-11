#!/bin/bash
# Boots: mitmproxy (transparent, as uid 1001) -> iptables redirect of outbound 443 -> virtual
# display + VNC -> Wine prefix with the mitmproxy CA trusted. Flows land in /captures (mount it).
set -euo pipefail
FLOWS=${FLOWS:-/captures/flows-$(date +%Y%m%d-%H%M%S).mitm}

# 1. capture proxy; its own uid is exempt from the redirect so it can reach the internet
su -s /bin/bash mitm -c "mitmdump --mode transparent --listen-port 8080 --set block_global=false \
   --set confdir=/home/mitm/.mitmproxy -w '$FLOWS' --set flow_detail=1" >/captures/mitm.log 2>&1 &
for i in $(seq 1 30); do [ -f /home/mitm/.mitmproxy/mitmproxy-ca-cert.cer ] && break; sleep 1; done
# nftables is missing under QEMU emulation (Rosetta off); fall back to the legacy backend.
# Under QEMU user emulation (Rosetta off) x86 iptables can't reach the kernel at all; then a
# native sidecar sharing this network namespace adds the same rule (see redirect-sidecar).
RULE="-t nat -A OUTPUT -p tcp --dport 443 -m owner ! --uid-owner 1001 -j REDIRECT --to-ports 8080"
if ! iptables $RULE 2>/dev/null && ! iptables-legacy $RULE 2>/dev/null; then
  echo "iptables unavailable here: run tools/capture/wine/redirect-sidecar <container> before using the client" | tee -a /captures/mitm.log
fi
cp /home/mitm/.mitmproxy/mitmproxy-ca-cert.pem /usr/local/share/ca-certificates/mitm.crt
update-ca-certificates >/dev/null 2>&1 || true

# 2. display + VNC (no password: bound to 127.0.0.1 by the docker -p flag)
Xvfb :0 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
# A plain US keymap before Wine starts, and x11vnc injecting keys through it (-xkb). Without
# this Wine's keyboard detection gets a muddled map and the number row reaches Windows programs
# as letters (a typed 2FA code arrived as five letters and a digit).
DISPLAY=:0 setxkbmap -layout us -model pc105 >/dev/null 2>&1 || true
su wine -c "DISPLAY=:0 openbox >/dev/null 2>&1 &"
x11vnc -display :0 -forever -shared -nopw -quiet -xkb >/dev/null 2>&1 &
websockify --web /usr/share/novnc 6080 localhost:5900 >/dev/null 2>&1 &

# 3. Wine prefix: seeded once from the template built into the image (see prepare-prefix), then
# kept on the /home/wine/.wine volume so the installed client and its sign-in survive restarts.
if [ ! -f /home/wine/.wine/system.reg ]; then
  echo "seeding the Wine prefix from /opt/wine-prefix"
  cp -a /opt/wine-prefix/. /home/wine/.wine/
  chown -R wine:wine /home/wine/.wine
fi
# Trust the mitmproxy CA in the Windows root store (idempotent; the CA itself is kept on the
# /home/mitm/.mitmproxy volume).
python3 /usr/local/bin/trust-ca.py /home/mitm/.mitmproxy/mitmproxy-ca-cert.cer /tmp/mitm-ca.reg
su wine -c "wine regedit /s /tmp/mitm-ca.reg" >/dev/null 2>&1 || true
# A persistent wineserver: otherwise Wine shuts services down (bzserv included) once no ordinary
# Windows program is running.
su wine -c "setsid wineserver -f -p >/dev/null 2>&1 &"
sleep 2
# Wine starts auto-start services only when a prefix boots (wineboot), which a seeded prefix
# doesn't do on restart: start the Backblaze service if the client is installed.
if [ -f "/home/wine/.wine/drive_c/Program Files/Backblaze/bzserv.exe" ]; then
  su wine -c "wine net start bzserv" >/dev/null 2>&1 || true
fi
echo "ready: http://127.0.0.1:6080/vnc.html ; run: docker exec -u wine <container> run-installer" | tee /captures/ready.txt
wait -n
