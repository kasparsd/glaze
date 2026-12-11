#!/usr/bin/env python3
"""In-container resource sampler for the Windows benchmark (runs inside a glaze-bzwine container).

  sampler.py OUT.jsonl [--interval 1.0] [--live LIVE.json]

Every interval it appends one JSON line with:
  t        wall-clock seconds (time.time())
  cg       container cgroup: cpu_us (usage_usec), rbytes/wbytes (io.stat, summed), mem (memory.current)
  net      eth0 and lo byte/packet counters (eth0 is the wire; lo is client <-> mitmproxy)
  g        per process group (the program name, Wine sets /proc/<pid>/comm to the .exe name;
           non-Wine processes are labelled u<uid>:<comm>):
             cpu     cumulative CPU ticks (utime+stime, 100/s) of every process of the group that
                     was ever seen, so a process that exits keeps what it used up to its last sample
             rchar wchar rb wb   same, from /proc/<pid>/io (rb/wb = bytes that reached storage)
             n rss pss hwm       live processes now; their RSS, PSS (kB) and the sum of peak RSS
SIGTERM or SIGINT stops it after one last sample. Reads only /proc and /sys/fs/cgroup; stdlib only.
"""
import collections, json, os, signal, sys, time

CG = "/sys/fs/cgroup"
WINE_UID = None
try:
    import pwd
    WINE_UID = pwd.getpwnam("wine").pw_uid
except Exception:
    pass

# Backup engine programs: the official bzserv/bzfilelist/bztransmit/bzfclean and Glaze's bzclient.
ENGINE = ("bzserv", "bzfilelist", "bztransmit", "bzfclean", "bzclient")

stop = False
def _stop(*_):
    global stop
    stop = True
signal.signal(signal.SIGTERM, _stop)
signal.signal(signal.SIGINT, _stop)


def readf(p):
    try:
        with open(p) as f:
            return f.read()
    except OSError:
        return ""


def kv(text):
    d = {}
    for line in text.splitlines():
        a = line.replace(":", " ").split()
        if len(a) >= 2:
            try:
                d[a[0]] = int(a[1])
            except ValueError:
                pass
    return d


def cgroup():
    cpu = kv(readf(f"{CG}/cpu.stat")).get("usage_usec", 0)
    rb = wb = 0
    for line in readf(f"{CG}/io.stat").splitlines():
        for tok in line.split()[1:]:
            k, _, v = tok.partition("=")
            if k == "rbytes": rb += int(v)
            elif k == "wbytes": wb += int(v)
    mem = int(readf(f"{CG}/memory.current").strip() or 0)
    return {"cpu_us": cpu, "rbytes": rb, "wbytes": wb, "mem": mem}


def netdev():
    out = {}
    for line in readf("/proc/net/dev").splitlines()[2:]:
        name, _, rest = line.partition(":")
        f = rest.split()
        name = name.strip()
        if name in ("eth0", "lo") and len(f) >= 10:
            out[name] = {"rx": int(f[0]), "rxp": int(f[1]), "tx": int(f[8]), "txp": int(f[9])}
    return out


last = {}          # (pid, starttime) -> dict of last seen cumulative values


def winexe(pid, comm):
    """Name of the Windows program a Wine process runs. Wine sets the process name to the .exe only
    for some launches (a program started by `wine C:\\x.exe` is called "main"), so read the command
    line: the first argument that is a Windows path to an .exe. A `wine <unix path>` launcher stub
    (a different process, only there because we start programs from a shell) is "launcher"."""
    try:
        args = readf(f"/proc/{pid}/cmdline").split("\0")
    except Exception:
        return comm
    for a in args:
        if a.lower().endswith(".exe") and "\\" in a:
            return a.rsplit("\\", 1)[1]
    if any(a.lower().endswith(".exe") for a in args):
        return "launcher"
    return comm


def scan(pss_for):
    live = {}
    for ent in os.listdir("/proc"):
        if not ent.isdigit():
            continue
        pid = int(ent)
        try:
            st = readf(f"/proc/{pid}/stat")
            if not st:
                continue
            comm = st[st.index("(") + 1:st.rindex(")")]
            rest = st[st.rindex(")") + 2:].split()
            ticks = int(rest[11]) + int(rest[12])
            start = int(rest[19])
            status = readf(f"/proc/{pid}/status")
            uid = int(next((l.split()[1] for l in status.splitlines() if l.startswith("Uid:")), "0"))
            s = {}
            for l in status.splitlines():
                if l.startswith("VmRSS:"): s["rss"] = int(l.split()[1])
                elif l.startswith("VmHWM:"): s["hwm"] = int(l.split()[1])
            io = kv(readf(f"/proc/{pid}/io"))
            label = comm if (WINE_UID is None or uid == WINE_UID) else f"u{uid}:{comm}"
            if WINE_UID is None or uid == WINE_UID:
                label = winexe(pid, comm)
            rec = {"label": label, "cpu": ticks, "rchar": io.get("rchar", 0), "wchar": io.get("wchar", 0),
                   "rb": io.get("read_bytes", 0), "wb": io.get("write_bytes", 0),
                   "rss": s.get("rss", 0), "hwm": s.get("hwm", 0), "pss": 0}
            if label in pss_for or label.startswith("bz"):
                rec["pss"] = kv(readf(f"/proc/{pid}/smaps_rollup")).get("Pss", rec["rss"])
            key = (pid, start)
            live[key] = rec
        except (OSError, ValueError, IndexError, StopIteration):
            continue
    for key, rec in live.items():
        prev = last.get(key)
        if prev:   # counters never go down; keep the highest seen
            for f in ("cpu", "rchar", "wchar", "rb", "wb", "hwm"):
                rec[f] = max(rec[f], prev[f])
        last[key] = rec
    groups = {}
    for key, rec in last.items():
        g = groups.setdefault(rec["label"], {"cpu": 0, "rchar": 0, "wchar": 0, "rb": 0, "wb": 0,
                                             "n": 0, "rss": 0, "pss": 0, "hwm": 0})
        for f in ("cpu", "rchar", "wchar", "rb", "wb"):
            g[f] += rec[f]
        if key in live:
            g["n"] += 1
            g["rss"] += rec["rss"]
            g["pss"] += rec["pss"]
            g["hwm"] += rec["hwm"]
    return groups


def main():
    out = sys.argv[1]
    interval = 1.0
    livef = None
    a = sys.argv[2:]
    while a:
        if a[0] == "--interval": interval = float(a[1]); a = a[2:]
        elif a[0] == "--live": livef = a[1]; a = a[2:]
        else: raise SystemExit("bad arg " + a[0])
    hist = collections.deque()
    f = open(out, "a")
    n = 0
    nxt = time.time()
    while True:
        t = time.time()
        g = scan(set())
        rec = {"t": round(t, 3), "cg": cgroup(), "net": netdev(), "g": g}
        f.write(json.dumps(rec, separators=(",", ":")) + "\n")
        n += 1
        if n % 10 == 0 or stop:
            f.flush()
        client = sum(v["cpu"] for k, v in g.items() if k.startswith(ENGINE))
        hist.append((t, client))
        while hist and t - hist[0][0] > 20:
            hist.popleft()
        if livef:
            dt = hist[-1][0] - hist[0][0]
            rate = (hist[-1][1] - hist[0][1]) / 100.0 / dt if dt > 0 else 0.0
            tmp = livef + ".tmp"
            with open(tmp, "w") as lf:
                json.dump({"t": t, "client_cpu_rate_20s": round(rate, 4), "samples": n}, lf)
            os.replace(tmp, livef)
        if stop:
            break
        nxt += interval
        delay = nxt - time.time()
        if delay < 0:
            nxt = time.time()
            delay = 0
        time.sleep(delay)
    f.close()


if __name__ == "__main__":
    main()
