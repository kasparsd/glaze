# Wine + Backblaze Windows client + transparent TLS capture, for protocol captures on a test
# account. amd64 only (the client is x86-64); on Apple Silicon it runs under emulation.
#
#   docker build --platform linux/amd64 -t glaze-bzwine tools/capture/wine
#   tools/capture/wine/run captures/<dir> /path/to/install_backblaze.exe
#
# `run` keeps the Wine prefix and mitmproxy's CA on named volumes, so the installed, signed-in
# client survives container restarts and image rebuilds.
#
# Open http://127.0.0.1:6080/vnc.html, then `docker exec -u wine <ctr> run-installer`.
# Wine 11 aborts at startup under Docker Desktop's x86 emulation on Apple Silicon (ntdll
# anon_mmap_fixed assertion); 9.0 is the version to try there. Override with --build-arg.
ARG WINE_VERSION=9.0.0.0~jammy-1
# trapfix.so, for 32- and 64-bit processes: see trapfix.c (memory faults under emulation).
FROM --platform=linux/amd64 ubuntu:22.04 AS trapfix
RUN apt-get update && apt-get install -y --no-install-recommends gcc gcc-multilib libc6-dev \
 && rm -rf /var/lib/apt/lists/*
COPY trapfix.c /src/
RUN mkdir -p /out/lib/x86_64-linux-gnu /out/lib/i386-linux-gnu \
 && gcc -O2 -fPIC -shared -m64 -o /out/lib/x86_64-linux-gnu/trapfix.so /src/trapfix.c -ldl \
 && gcc -O2 -fPIC -shared -m32 -o /out/lib/i386-linux-gnu/trapfix.so /src/trapfix.c -ldl

# ntdll.so (x86_64) rebuilt from the same Wine release without the segment loads Rosetta can't do
# (selector 0x2b in leave_handler and iretq; patches/rosetta-segments.py) and keeping the signal
# frame's xsave xfeatures that Rosetta checks on sigreturn (patches/rosetta-xstate.py). WINE_SOURCE must be the upstream release of WINE_VERSION; change both together.
FROM --platform=linux/amd64 ubuntu:22.04 AS ntdll
ARG WINE_SOURCE=9.0
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl xz-utils gcc make flex bison python3 libc6-dev \
 && rm -rf /var/lib/apt/lists/*
COPY patches/rosetta-segments.py patches/rosetta-xstate.py /src/
RUN cd /src && curl -fsSL https://dl.winehq.org/wine/source/${WINE_SOURCE%%.*}.0/wine-${WINE_SOURCE}.tar.xz | tar xJ \
 && python3 rosetta-segments.py wine-${WINE_SOURCE}/dlls/ntdll/unix/signal_x86_64.c \
 && python3 rosetta-xstate.py wine-${WINE_SOURCE}/dlls/ntdll/unix/signal_x86_64.c \
 && cd wine-${WINE_SOURCE} \
 && ./configure --enable-win64 --without-x --without-freetype --without-mingw --without-gnutls \
      --without-vulkan --without-opengl --without-unwind >/dev/null \
 && make -j"$(nproc)" dlls/ntdll/ntdll.so >/dev/null \
 && mkdir -p /out && cp dlls/ntdll/ntdll.so /out/

FROM --platform=linux/amd64 ubuntu:22.04
ARG WINE_VERSION
ENV DEBIAN_FRONTEND=noninteractive WINEARCH=win64 WINEPREFIX=/home/wine/.wine \
    WINEDEBUG=-all DISPLAY=:0 LANG=C.UTF-8
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl gnupg xvfb x11vnc novnc websockify openbox xdotool \
      iptables python3 python3-pip cabextract xz-utils procps sudo xauth x11-xkb-utils \
      winbind \
 && mkdir -pm755 /etc/apt/keyrings \
 && curl -fsSL https://dl.winehq.org/wine-builds/winehq.key -o /etc/apt/keyrings/winehq-archive.key \
 && curl -fsSL https://dl.winehq.org/wine-builds/ubuntu/dists/jammy/winehq-jammy.sources \
      -o /etc/apt/sources.list.d/winehq-jammy.sources \
 && dpkg --add-architecture i386 && apt-get update \
 && apt-get install -y --install-recommends \
      winehq-stable=${WINE_VERSION} wine-stable=${WINE_VERSION} \
      wine-stable-amd64=${WINE_VERSION} wine-stable-i386:i386=${WINE_VERSION} \
 && pip3 install --no-cache-dir mitmproxy \
 && rm -rf /var/lib/apt/lists/*
RUN useradd -m -u 1000 -s /bin/bash wine && useradd -m -u 1001 -s /usr/sbin/nologin mitm \
 && mkdir -p /captures && chmod 777 /captures
# Wine Mono, pre-fetched into Wine's download cache so `wineboot -i` installs it without a
# prompt. 8.1.0 is the version Wine 9.0 asks for; change both together.
ARG WINE_MONO_VERSION=8.1.0
RUN mkdir -p /home/wine/.cache/wine \
 && curl -fsSL -o /home/wine/.cache/wine/wine-mono-${WINE_MONO_VERSION}-x86.msi \
      https://dl.winehq.org/wine/wine-mono/${WINE_MONO_VERSION}/wine-mono-${WINE_MONO_VERSION}-x86.msi \
 && chown -R wine:wine /home/wine/.cache
# Wine Gecko too: the installer draws its licence checkbox and sign-in form as HTML (mshtml).
# 2.47.4 is the version Wine 9.0 asks for.
ARG WINE_GECKO_VERSION=2.47.4
RUN for a in x86 x86_64; do \
      curl -fsSL -o /home/wine/.cache/wine/wine-gecko-${WINE_GECKO_VERSION}-$a.msi \
        https://dl.winehq.org/wine/wine-gecko/${WINE_GECKO_VERSION}/wine-gecko-${WINE_GECKO_VERSION}-$a.msi; \
    done && chown -R wine:wine /home/wine/.cache
COPY --from=trapfix /out/lib/ /usr/local/lib/
COPY --from=ntdll /out/ /tmp/wine-unix/
RUN for f in ntdll.so; do \
      orig=/opt/wine-stable/lib64/wine/x86_64-unix/$f; \
      mv "$orig" "$orig.orig" && install -m755 /tmp/wine-unix/$f "$orig"; \
    done && rm -r /tmp/wine-unix
# ld.so expands $LIB per process (lib/i386-linux-gnu or lib/x86_64-linux-gnu).
ENV LD_PRELOAD=/usr/local/\$LIB/trapfix.so WINE_GECKO_VERSION=${WINE_GECKO_VERSION}
COPY entrypoint.sh trust-ca.py run-installer prepare-prefix win10-compat.manifest /usr/local/bin/
RUN chmod +x /usr/local/bin/entrypoint.sh /usr/local/bin/run-installer /usr/local/bin/prepare-prefix
# The prefix is built here once (see prepare-prefix) and kept at /opt/wine-prefix. /home/wine/.wine
# is meant to be a volume: entrypoint.sh seeds it from the template on first start, and the
# installed, signed-in client then survives container restarts and image rebuilds.
RUN su wine -c "xvfb-run -a /usr/local/bin/prepare-prefix" \
 && mv /home/wine/.wine /opt/wine-prefix \
 && install -d -o wine -g wine /home/wine/.wine \
 && install -d -o mitm -g mitm /home/mitm/.mitmproxy
# Mount points: the prefix, and mitmproxy's CA (kept so the CA trusted in the prefix stays valid).
VOLUME ["/home/wine/.wine", "/home/mitm/.mitmproxy"]
EXPOSE 6080
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
