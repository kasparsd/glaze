#!/usr/bin/env python3
"""Windows benchmark driver: the official Backblaze client vs bzclient.exe, both under Wine in
their own container (see README.md). Runs on the Mac and drives the containers with `docker exec`.

  bench.py setup                         limits, tools, environment record
  bench.py run <client> <set> [opts]     one measured pass: official | glaze, set = tiny-r1 ...
  bench.py rescan <client> [--tag t]     measured pass with no change (scan cost)
  bench.py incr <client>                 apply the incr overlay, then one measured pass
  bench.py idle <client> [--minutes 15]  both clients running, nothing changing
  bench.py matrix [--reps N]             the whole plan, the two clients interleaved
  bench.py stage <client> <set>          copy and extract a data set only

Containers: BENCH_OFFICIAL (default glaze-bzwine3), BENCH_GLAZE (default glaze-bzwine2).
Data sets: gen-dataset.py output in BENCH_DATA (default ~/.cache/glaze-bench-windows).
Results: bench/windows/results/<session>/<client>-<name>/ (run.json, flows.json, samples.jsonl.gz).
"""
import argparse, gzip, json, os, re, shutil, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
DATA = os.environ.get("BENCH_DATA", os.path.expanduser("~/.cache/glaze-bench-windows"))
CONT = {"official": os.environ.get("BENCH_OFFICIAL", "glaze-bzwine3"),
        "glaze": os.environ.get("BENCH_GLAZE", "glaze-bzwine2")}
SESSION = os.environ.get("BENCH_SESSION", time.strftime("%Y%m%d"))
RESULTS = os.path.join(HERE, "results", SESSION)
CPUS = os.environ.get("BENCH_CPUS", "2")
MEM = os.environ.get("BENCH_MEM", "3g")
DRIVE_C = "/home/wine/.wine/drive_c"
BZDATA = DRIVE_C + "/ProgramData/Backblaze/bzdata"
GLAZE_EXE = os.environ.get("BENCH_GLAZE_EXE", "/opt/bzclient-fixed.exe")   # 99916a1 build = /opt/bzclient-bench.exe
GLAZE_DATA = os.environ.get("BENCH_GLAZE_DATA", r"C:\glaze-bench")
GLAZE_PROFILE = os.environ.get("BENCH_GLAZE_PROFILE", "default")
GLAZE_SERVER_ARGS = []   # e.g. a different --profile
QUIET_CORES = float(os.environ.get("BENCH_QUIET_CORES", "0.04"))   # "idle" = client under this many cores for 20 s
EXPECT = {"tiny": 20000, "docs": 1500, "media": 30, "large": 2}


def log(*a):
    print(time.strftime("%H:%M:%S"), *a, flush=True)


def sh(args, check=True, timeout=None, input=None):
    r = subprocess.run(args, capture_output=True, text=True, timeout=timeout, input=input)
    if check and r.returncode != 0:
        raise RuntimeError(f"{args[:6]} failed ({r.returncode}): {r.stderr[-500:]}")
    return r


def dx(client, cmd, user="wine", check=True, timeout=None, detach=False, privileged=False):
    a = ["docker", "exec"] + (["-d"] if detach else []) + (["--privileged"] if privileged else []) + ["-u", user, "-e", "DISPLAY=:0", CONT[client], "sh", "-c", cmd]
    return sh(a, check=check, timeout=timeout)


def now_in(client):
    return float(dx(client, "date +%s.%N", user="root").stdout.strip())


def drop_caches():
    sh(["docker", "run", "--rm", "--privileged", "--pid=host", "alpine:3", "sh", "-c",
        "sync; echo 3 > /proc/sys/vm/drop_caches"])


def flows_file(client):
    return dx(client, "ls -t /captures/flows-*.mitm | head -1", user="root").stdout.strip()


def flows_size(client):
    return int(dx(client, f"stat -c %s {flows_file(client)}", user="root").stdout.strip())


def finished(client, name):
    """Measured already, or deliberately skipped (a `skip-<client>-<name>` marker file, with the reason inside)."""
    return (os.path.exists(os.path.join(RESULTS, f"{client}-{name}", "run.json"))
            or os.path.exists(os.path.join(RESULTS, f"skip-{client}-{name}")))


class Stalled(Exception):
    pass


def official_stalled(client):
    """The official bztransmit waits forever when the -threadpush children it starts never run (seen once,
    right after a Docker restart; it then blocks every later pass). 'All sub_threads busy for numMillis=N'
    or 'Some sub_threads busy' (the end-of-run wait) in the newest log line, with N over 5 minutes, means
    it is stuck: the -threadpush children it launched never ran (seen at the start of a pass)."""
    r = dx(client, f"f=$(ls -t {BZDATA}/bzlogs/bztransmit/bztransmit*.log | head -1); tail -n 1 \"$f\" | grep -o 'sub_threads busy for numMillis=[0-9]*'", check=False)
    m = re.search(r"numMillis=(\d+)", r.stdout)
    return bool(m and int(m.group(1)) > 300_000)


def remaining_files(client):
    r = dx(client, f"grep -o 'remainingnumfilesforbackup=\\\"[0-9]*' {BZDATA}/bzreports/bzstat_remainingbackup.xml | grep -o '[0-9]*$'", check=False)
    return int(r.stdout.strip() or -1)


def official_settle(client, max_loops=6):
    """Before a measured official run the client must have nothing left to send. After the Docker crash and
    the stale-state cleanup it re-sent 6,970 tiny-r1 files inside the docs-r6 window (its bz_done had lost
    about 2,000 lines), which made that run unusable. So: kill leftovers, scan, update stats and let it
    finish whatever it thinks is outstanding, unmeasured, until `remainingnumfilesforbackup` is 0."""
    for i in range(max_loops):
        if official_stalled(client):
            official_recover(client)
        trigger_official(client)
        left = remaining_files(client)
        log(f"settle {client}: loop {i+1}, remaining files {left}")
        if left == 0:
            return True
        last, idle = done_count(client, "."), 0
        t_end = time.time() + 3600
        while time.time() < t_end and idle < 6:      # 6 x 30 s without a new bz_done line
            time.sleep(30)
            rescue_threadpush(client)
            n = done_count(client, ".")
            idle = idle + 1 if n == last else 0
            last = n
            if official_stalled(client):
                break
    log(f"settle {client}: still {remaining_files(client)} remaining after {max_loops} loops (continuing)")
    return False


RESCUED = {}


def rescue_threadpush(client, min_age_s=25):
    """Root cause of the official stalls (seen 4 times since the Docker restart, never before): some of the
    `bztransmit -threadpush <instruction xml>` children that the uploading bztransmit starts at the start of a
    pass are never created, so their instruction file stays in bzthread with no output file and the parent
    waits for them for ever. We find them in the log (the parent logs "Gen SHM path ... size: N" for each
    launch, a child that really started logs "about to threadpush N bytes") and start the missing child by
    hand with the same command line once the instruction file is `min_age_s` old. Counted in run.json
    (`rescued_threadpush`). Returns how many it started."""
    r = dx(client, f"cd {BZDATA}/bzthread 2>/dev/null && now=$(date +%s) && for f in bzt_*_instru_*_bzt.xml; do "
                   "[ -e \"$f\" ] || continue; o=$(echo $f | sed 's/_instru_/_output_/'); [ -e \"$o\" ] && continue; "
                   "echo \"$f $((now-$(stat -c %Y $f)))\"; done", check=False)
    cand = [(ln.split()[0], int(ln.split()[1])) for ln in r.stdout.splitlines() if len(ln.split()) == 2 and ln.split()[1].isdigit()]
    cand = [(f, age) for f, age in cand if age >= min_age_s]
    if not cand:
        return 0
    lg = dx(client, f"f=$(ls -t {BZDATA}/bzlogs/bztransmit/bztransmit*.log | head -1); "
                    "grep -E 'Gen SHM path|about to threadpush' \"$f\" | tail -300", check=False).stdout
    sizes = {}       # seq -> bytes  (parent's launches)
    started = []     # bytes of children that really started
    for ln in lg.splitlines():
        m = re.search(r"Gen SHM path: bzt_\d+_(\d+)\.shm\s+size: (\d+)", ln)
        if m:
            sizes[int(m.group(1))] = int(m.group(2))
        m = re.search(r"about to threadpush (\d+) bytes", ln)
        if m:
            started.append(int(m.group(1)))
    n = 0
    for f, age in cand:
        m = re.search(r"_instru_\d+_(\d+)_bzt\.xml$", f)
        size = sizes.get(int(m.group(1))) if m else None
        if size is None or size in started:
            continue          # unknown, or its child did start (still uploading)
        dx(client, f"cd '{DRIVE_C}/Program Files/Backblaze' && (setsid wine bztransmit.exe -threadpush "
                   f"'C:\\ProgramData\\Backblaze\\bzdata\\bzthread\\{f}' >/dev/null 2>&1 &)", check=False)
        n += 1
    if n:
        RESCUED[client] = RESCUED.get(client, 0) + n
        log(f"rescue {client}: started {n} orphaned -threadpush child(ren) (total {RESCUED[client]})")
    return n


def official_recover(client):
    dx(client, "pkill -f '[b]ztransmit.exe'; sleep 2; cd " + BZDATA + " && rm -f bzbackup/bzdatacenter/bz_todo_* bzthread/*", user="root", check=False)


def preflight(min_free_gb=3.0):
    """Stop with a clear message when Docker or a machine is not in a measurable state (Docker Desktop
    died once in the middle of a matrix). Re-run the same command to resume: finished runs are skipped."""
    problems = []
    # The Mac slept through part of the first matrix run: the matrix must run under `caffeinate -dims`.
    if not subprocess.run(["pgrep", "-x", "caffeinate"], capture_output=True).stdout.strip():
        problems.append("caffeinate is not running (run: caffeinate -dims python3 bench.py matrix), so the Mac may idle-sleep")
    elif not globals().get("_SLEEP_LOGGED"):
        globals()["_SLEEP_LOGGED"] = True
        log("preflight: caffeinate -dims is running, idle sleep prevented")
    if subprocess.run(["docker", "info"], capture_output=True).returncode != 0:
        raise SystemExit("PREFLIGHT: docker is not answering; restart Docker Desktop, bring the machines back "
                         "(README: Recovering after a Docker restart) and re-run this command to resume")
    free = shutil.disk_usage(HERE).free / 1e9
    if free < min_free_gb:
        problems.append(f"Mac disk has only {free:.1f} GB free")
    for name, c in CONT.items():
        st = subprocess.run(["docker", "inspect", c, "--format", "{{.State.Running}}"], capture_output=True, text=True).stdout.strip()
        if st != "true":
            problems.append(f"{c} is not running")
            continue
        r = dx(name, "pgrep -f '[m]itmdump' >/dev/null && echo mitm; iptables -t nat -S OUTPUT | grep -q 'REDIRECT --to-ports 8080' && echo redirect; "
                     "pgrep -x wineserver >/dev/null && echo wineserver" + ("; pgrep -f '[b]zserv.exe' >/dev/null && echo bzserv" if name == "official" else ""),
               user="root", check=False)
        have = set(r.stdout.split())
        for need in ["mitm", "redirect", "wineserver"] + (["bzserv"] if name == "official" else []):
            if need not in have:
                problems.append(f"{c}: {need} is not running")
    if problems:
        raise SystemExit("PREFLIGHT: " + "; ".join(problems))


def rotate_flows_if_low(min_free_gb=6.0):
    """Mac disk guard: when free space is low, restart mitmproxy on a new flow file in every container and
    gzip the old one (flows hold the uploaded bytes, so they grow by about the upload size)."""
    if shutil.disk_usage(HERE).free / 1e9 >= min_free_gb:
        return
    for c in CONT:
        old = flows_file(c)
        new = f"/captures/flows-{time.strftime('%Y%m%d-%H%M%S')}.mitm"
        dx(c, "pkill -TERM -f '[m]itmdump' ; sleep 3", user="root", check=False)
        dx(c, f"su -s /bin/bash mitm -c \"mitmdump --mode transparent --listen-port 8080 --set block_global=false "
              f"--set confdir=/home/mitm/.mitmproxy -w {new} --set flow_detail=1\" >>/captures/mitm.log 2>&1", user="root", detach=True)
        time.sleep(5)
        dx(c, f"gzip -f {old}", user="root", check=False, timeout=900)
        log(f"rotated mitm flows in {c}: {old} -> {new}; free {shutil.disk_usage(HERE).free/1e9:.1f} GB")


# ---------------------------------------------------------------------------------- setup
def setup(a):
    os.makedirs(RESULTS, exist_ok=True)
    for c in CONT.values():
        sh(["docker", "update", f"--cpus={CPUS}", f"--memory={MEM}", f"--memory-swap={MEM}", c])
        sh(["docker", "exec", "-u", "root", c, "sh", "-c", "mkdir -p /opt/bench /tmp/bench && chmod 1777 /tmp/bench"])
        for f in ("sampler.py", "flowsum.py"):
            sh(["docker", "cp", os.path.join(HERE, f), f"{c}:/opt/bench/{f}"])
        sh(["docker", "exec", "-u", "root", c, "sh", "-c",
            f"mkdir -p {DRIVE_C}/bench && chown wine:wine {DRIVE_C}/bench"])
    env = {"when": time.strftime("%Y-%m-%d %H:%M:%S"), "cpus": CPUS, "memory": MEM}
    env["docker_vm"] = sh(["docker", "info", "--format", "{{.NCPU}} CPUs, {{.MemTotal}} bytes, {{.OperatingSystem}}, kernel {{.KernelVersion}}"]).stdout.strip()
    env["mac_cpu"] = sh(["sysctl", "-n", "machdep.cpu.brand_string"], check=False).stdout.strip()
    for name, c in CONT.items():
        e = {}
        e["container"] = c
        e["limits"] = sh(["docker", "inspect", c, "--format", "cpus={{.HostConfig.NanoCpus}}ns mem={{.HostConfig.Memory}}"]).stdout.strip()
        e["wine"] = dx(name, "wine --version 2>/dev/null", check=False).stdout.strip()
        e["nproc_inside"] = dx(name, "nproc", user="root").stdout.strip()
        e["cgroup_cpu_max"] = dx(name, "cat /sys/fs/cgroup/cpu.max", user="root").stdout.strip()
        e["rosetta"] = dx(name, "ps -eo args | grep -c '[r]osetta'", user="root").stdout.strip() + " processes run under Rosetta"
        if name == "official":
            e["version"] = dx(name, f"cat '{BZDATA}/bzreports/bzserv_version.txt'", check=False).stdout.strip()[:80]
            info = dx(name, f"grep -o 'num_backup_threads=\"[^\"]*\"\\|net_auto_throttle=\"[^\"]*\"\\|net_throttle=\"[^\"]*\"\\|backup_schedule_type=\"[^\"]*\"' {BZDATA}/bzinfo.xml", check=False).stdout.split()
            e["performance_settings"] = info
        else:
            e["bzclient_sha256"] = dx(name, f"sha256sum {GLAZE_EXE}", check=False).stdout.split()[0:1]
        env[name] = e
    env["git_head"] = sh(["git", "-C", HERE, "rev-parse", "--short", "HEAD"]).stdout.strip()
    json.dump(env, open(os.path.join(RESULTS, "env.json"), "w"), indent=1)
    log("setup done:", json.dumps(env)[:400])


# ---------------------------------------------------------------------------------- data
def stage(client, name):
    tar = os.path.join(DATA, name + ".tar")
    meta = json.load(open(os.path.join(DATA, name + ".json")))
    c = CONT[client]
    sh(["docker", "cp", tar, f"{c}:/tmp/bench/{name}.tar"])
    sh(["docker", "exec", "-u", "root", c, "chown", "wine", f"/tmp/bench/{name}.tar"])
    dx(client, f"cd {DRIVE_C}/bench && tar -xf /tmp/bench/{name}.tar")
    dx(client, f"rm -f /tmp/bench/{name}.tar", user="root")
    if name == "incr":
        dx(client, f"cd {DRIVE_C}/bench && xargs -d '\\n' rm -f < incr.delete && rm -f incr.delete")
    return meta


# ---------------------------------------------------------------------------------- completion
def done_count(client, pattern):
    """Lines in the official client's bz_done files for paths matching `pattern` (ERE, on the
    Windows path with doubled backslashes)."""
    r = dx(client, f"cat {BZDATA}/bzbackup/bzdatacenter/bz_done_*.dat | grep -icE '{pattern}' || true", check=False)
    return int((r.stdout.strip() or "0").splitlines()[-1])


def live(client):
    r = dx(client, "cat /tmp/bench/live.json 2>/dev/null", user="root", check=False)
    try:
        return json.loads(r.stdout)
    except Exception:
        return {}


def wait_quiet(client, minimum_s=20, timeout=600):
    """Wait until the client's processes used under QUIET_CORES cores over 20 s, twice in a row."""
    t0, ok = time.time(), 0
    while time.time() - t0 < timeout:
        time.sleep(5)
        v = live(client)
        if v and time.time() - v.get("t", 0) < 15 and v.get("client_cpu_rate_20s", 9) < QUIET_CORES and time.time() - t0 >= minimum_s:
            ok += 1
            if ok >= 2:
                return True
        else:
            ok = 0
    return False


# ---------------------------------------------------------------------------------- measuring
class Run:
    def __init__(self, client, name, interval=1.0):
        self.client, self.name, self.interval = client, name, interval
        self.dir = os.path.join(RESULTS, f"{client}-{name}")
        os.makedirs(self.dir, exist_ok=True)
        self.rid = f"{client}-{name}"
        self.marks = {}

    def start(self):
        c = self.client
        dx(c, f"rm -rf /tmp/bench/{self.rid}; mkdir -p /tmp/bench/{self.rid}", user="root")
        drop_caches()
        self.flow_off = flows_size(c)
        dx(c, f"python3 /opt/bench/sampler.py /tmp/bench/{self.rid}/samples.jsonl --interval {self.interval} "
              f"--live /tmp/bench/live.json", user="root", detach=True, privileged=True)   # privileged: CAP_SYS_PTRACE, to read /proc/<pid>/io of other users
        time.sleep(self.interval * 3 + 2)
        self.marks["sampler_started"] = now_in(c)

    def mark(self, k):
        self.marks[k] = now_in(self.client)
        return self.marks[k]

    def finish(self, extra):
        c = self.client
        time.sleep(self.interval * 2)
        dx(c, "pkill -TERM -f /opt/bench/sampler.py || true", user="root", check=False)
        time.sleep(2)
        time.sleep(3)   # let mitmproxy flush the last flows
        t1 = self.marks.get("end", now_in(c))
        f = flows_file(c)
        fs = dx(c, f"python3 /opt/bench/flowsum.py {f} {self.flow_off} {self.marks.get('trigger', 0) - 1} {t1 + 5}",
                user="root", check=False, timeout=900)
        try:
            flows = json.loads(fs.stdout)
        except Exception:
            flows = {"error": (fs.stdout + fs.stderr)[-300:]}
        json.dump(flows, open(os.path.join(self.dir, "flows.json"), "w"), indent=1)
        sh(["docker", "cp", f"{CONT[c]}:/tmp/bench/{self.rid}/samples.jsonl", os.path.join(self.dir, "samples.jsonl")])
        with open(os.path.join(self.dir, "samples.jsonl"), "rb") as fi, gzip.open(os.path.join(self.dir, "samples.jsonl.gz"), "wb", 6) as fo:
            shutil.copyfileobj(fi, fo)
        os.remove(os.path.join(self.dir, "samples.jsonl"))
        meta = {"client": c, "name": self.name, "marks": self.marks, "container": CONT[c], **extra}
        json.dump(meta, open(os.path.join(self.dir, "run.json"), "w"), indent=1)
        log(f"{self.rid}: wall_total={meta.get('wall_total_s')} s, requests={flows.get('requests')}, "
            f"req_body={flows.get('req_body')}")
        return meta


def trigger_official(client):
    """What "back up now" takes with the official client: bzfilelist (the scan) runs on its own every
    hour and bzserv starts a backup pass only after `bztransmit -updatebackupstats` (also hourly)
    notices new files, so we run both by hand instead of waiting up to an hour for the clock."""
    d = f'cd "{DRIVE_C}/Program Files/Backblaze"'
    dx(client, f"{d} && wine bzfilelist.exe >/dev/null 2>&1", timeout=3600)
    dx(client, f"{d} && wine bztransmit.exe -updatebackupstats >/dev/null 2>&1", timeout=600)


def glaze_cmd(args, threads=None):
    th = f"--threads {threads} " if threads else ""
    return f"cd /tmp && wine {GLAZE_EXE} --data '{GLAZE_DATA}' --profile {GLAZE_PROFILE} {th}{args}"


def measured_pass(client, name, pattern, expect_new, threads=None, glaze_args=None, extra=None, timeout=4 * 3600):
    preflight()
    rotate_flows_if_low()
    """One measured pass. Official: run bzfilelist by hand, then wait for `expect_new` new bz_done lines
    matching `pattern` and for its processes to go quiet. Glaze: `backup C:\\bench` to exit."""
    r = Run(client, name)
    rescued0 = RESCUED.get(client, 0)
    base = done_count(client, pattern) if client == "official" else None
    r.start()
    t = r.mark("trigger")
    meta = {"threads": threads, "expected_new": expect_new, **(extra or {})}
    if client == "official":
        trigger_official(client)
        r.mark("scan_returned")
        deadline = time.time() + timeout
        while time.time() < deadline:
            n = done_count(client, pattern) - base
            if n >= expect_new:
                r.mark("files_done")
                break
            time.sleep(5)
            rescue_threadpush(client)
            if official_stalled(client):
                r.mark("end")
                r.finish({"invalid": "official bztransmit stalled (all sub_threads busy > 5 min)", **meta})
                os.rename(r.dir, r.dir + "-STALLED-" + time.strftime("%H%M%S"))
                official_recover(client)
                raise Stalled(f"{client} {name}: official stalled; recovered. Delete the staged tree and re-run.")
        else:
            meta["timed_out"] = True
        meta["done_lines"] = done_count(client, pattern) - base
        meta["quiet"] = wait_quiet(client, minimum_s=45)
        # After the last file the official bztransmit can hang in its end-of-run wait for -threadpush
        # children that never started (docs-r6: still there 3 h later). Note it and clear it for the next run.
        stuck = dx(client, "pgrep -f '[b]ztransmit.exe' >/dev/null && echo yes || echo no", check=False).stdout.strip() == "yes"
        meta["bztransmit_still_running_after_quiet"] = stuck
        meta["rescued_threadpush"] = RESCUED.get(client, 0) - rescued0
        if stuck and official_stalled(client):
            meta["end_of_run_hang"] = True
            official_recover(client)
        r.mark("end")
        meta["wall_files_s"] = round(r.marks.get("files_done", r.marks["end"]) - t, 1)
    else:
        args = glaze_args or "backup 'C:\\bench'"
        # A pass can stop early (Backblaze refused batches; --max-failures 3). A user's client would try again
        # on its next pass, so we run passes until nothing is pending or rejected, at most 12, and count
        # them all in the window. `passes` and `refusals` are in run.json: a run with refusals is flagged.
        passes, refused_total, outs = 0, 0, []
        while True:
            res = dx(client, glaze_cmd(args, threads), check=False, timeout=timeout)
            passes += 1
            out = res.stdout
            m = re.search(r"(\d+) refused", out)
            refused_total += int(m.group(1)) if m else 0
            done = bool(re.search(r"\b0 pending, 0 rejected", out) or "nothing to do" in out) and res.returncode == 0
            outs.append(out[-600:])
            if done or passes >= 12 or res.returncode != 0 or args.startswith("watch"):
                break
        r.mark("end")
        meta["exit"] = res.returncode
        meta["passes"] = passes
        meta["refused_batches"] = refused_total
        meta["complete"] = done
        meta["stdout_tail"] = "\n---\n".join(outs)[-2500:]
        meta["stderr_tail"] = res.stderr[-600:]
        meta["wall_files_s"] = round(r.marks["end"] - t, 1)
    meta["wall_total_s"] = round(r.marks["end"] - t, 1)
    return r.finish(meta)


def run_set(client, name, threads=None, tag=""):
    if finished(client, name + tag):
        return log(f"skip {client} {name}{tag}: already measured")
    if client == "official":
        official_settle(client)          # before staging: the staged files must not be part of the settling
    meta = stage(client, name)
    kind = name.split("-r")[0]
    pat = r"\\bench\\" + name + r"\\"
    log(f"run {client} {name}: {meta['files']} files, {meta['bytes']/1e6:.1f} MB")
    return measured_pass(client, name + tag, pat, meta["files"], threads=threads,
                         extra={"set": name, "files": meta["files"], "bytes": meta["bytes"], "tar_sha256": meta["tar_sha256"]})


def run_rescan(client, tag, threads=None):
    if finished(client, f"rescan-{tag}"):
        return log(f"skip {client} rescan-{tag}: already measured")
    log(f"rescan {client} {tag}")
    return measured_pass(client, f"rescan-{tag}", r"\\bench\\NOSUCHPATH", 0, threads=threads, extra={"kind": "rescan"})


def run_incr(client, threads=None):
    if finished(client, "incr"):
        return log(f"skip {client} incr: already measured")
    if client == "official":
        official_settle(client)
    meta = stage(client, "incr")
    pat = r"\\bench\\(tiny-r1|docs-r1|large-r1)\\"
    log(f"incr {client}: {meta['files']-1} changed/added files")
    return measured_pass(client, "incr", pat, meta["files"] - 1, threads=threads,
                         extra={"set": "incr", "files": meta["files"] - 1, "bytes": meta["bytes"], "deleted": meta["deleted"]})


def run_idle(client, minutes, interval=5.0):
    c = client
    if finished(c, f"idle-{minutes}m"):
        return log(f"skip {c} idle: already measured")
    preflight()
    r = Run(c, f"idle-{minutes}m", interval)
    r.start()
    if c == "glaze":
        # Glaze as a user runs it for continuous backup: `watch` on the folder; wait for its first pass.
        dx(c, glaze_cmd("watch 'C:\\bench' >/tmp/bench/watch.out 2>&1"), detach=True)
        time.sleep(30)
    quiet = wait_quiet(c, minimum_s=60, timeout=1800)
    r.mark("trigger")
    log(f"idle {c}: {minutes} min (settled={quiet})")
    time.sleep(minutes * 60)
    r.mark("end")
    if c == "glaze":
        dx(c, "pkill -f '[b]zclient-' || true", user="root", check=False)
        time.sleep(2)
    return r.finish({"kind": "idle", "minutes": minutes, "wall_total_s": minutes * 60, "settled": quiet})


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("setup")
    for n in ("run", "stage"):
        p = sub.add_parser(n); p.add_argument("client"); p.add_argument("set"); p.add_argument("--threads", type=int); p.add_argument("--tag", default="")
    p = sub.add_parser("rescan"); p.add_argument("client"); p.add_argument("--tag", default="x"); p.add_argument("--threads", type=int)
    p = sub.add_parser("incr"); p.add_argument("client"); p.add_argument("--threads", type=int)
    p = sub.add_parser("idle"); p.add_argument("client"); p.add_argument("--minutes", type=int, default=15)
    p = sub.add_parser("matrix"); p.add_argument("--reps", type=int, default=3); p.add_argument("--idle-minutes", type=int, default=15)
    a = ap.parse_args()
    os.makedirs(RESULTS, exist_ok=True)
    if a.cmd == "setup": setup(a)
    elif a.cmd == "stage": stage(a.client, a.set)
    elif a.cmd == "run": run_set(a.client, a.set, a.threads, a.tag)
    elif a.cmd == "rescan": run_rescan(a.client, a.tag, a.threads)
    elif a.cmd == "incr": run_incr(a.client, a.threads)
    elif a.cmd == "idle": run_idle(a.client, a.minutes)
    elif a.cmd == "matrix":
        for cl in ("official", "glaze"):
            run_rescan(cl, "baseline-empty")     # scan cost of the empty C:\\bench (plus, official, the rest of C:)
        for rep in range(1, a.reps + 1):
            order = ["official", "glaze"] if rep % 2 else ["glaze", "official"]   # who goes first alternates
            for kind in ("tiny", "docs", "media", "large"):
                if kind == "large" and rep > 2:
                    continue
                # official docs-r1 was contaminated by an unmeasured manual start while recovering the stall,
                # so docs rep 1 is docs-r8 for both clients (Glaze's docs-r1 run is kept as an extra data point).
                setname = f"{kind}-r8" if (kind, rep) == ("docs", 1) else f"{kind}-r{rep}"
                for cl in order:
                    run_set(cl, setname)
            for cl in order:
                run_rescan(cl, f"after-r{rep}")
        for cl in ("official", "glaze"):
            run_incr(cl)
        for cl in ("official", "glaze"):
            run_rescan(cl, "after-incr")
        for cl in ("official", "glaze"):
            run_idle(cl, a.idle_minutes)


if __name__ == "__main__":
    main()
