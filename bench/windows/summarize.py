#!/usr/bin/env python3
"""Turn bench.py results into numbers and Markdown tables.

  summarize.py results/<session> [--json out.json] [--md]

Per run: wall time, CPU seconds (engine programs, Wine's own processes, total), peak and mean
RSS/PSS of the engine, disk reads and writes (syscall bytes and bytes that reached storage), network
bytes at the container interface and requests/bytes at mitmproxy. Per data set it prints the median
and range over repetitions. "Engine" = the programs that do the backup: bzserv, bzfilelist,
bztransmit, bzfclean (official) and bzclient (Glaze). "Wine" = the Wine user's other processes
(wineserver, services, explorer ...). The GUI tray (bzbuitray) is reported apart.
"""
import collections, glob, gzip, json, os, statistics, sys

ENGINE = ("bzserv", "bzfilelist", "bztransmit", "bzfclean", "bzclient")
TRAY = ("bzbuitray", "bzbui")


def kind_of(label):
    if label.startswith(ENGINE):
        return "engine"
    if label.startswith(TRAY):
        return "tray"
    if label.startswith("u"):
        if label.startswith("u1001:"):
            return "mitm"
        return "other"
    if label.startswith(("bzinstall", "bzdoinstall", "bzrestore")):
        return "other"
    return "wine"


def load(rdir):
    run = json.load(open(os.path.join(rdir, "run.json")))
    flows = json.load(open(os.path.join(rdir, "flows.json"))) if os.path.exists(os.path.join(rdir, "flows.json")) else {}
    rows = [json.loads(l) for l in gzip.open(os.path.join(rdir, "samples.jsonl.gz"), "rt")]
    return run, flows, rows


def analyze(rdir):
    run, flows, rows = load(rdir)
    t0, t1 = run["marks"]["trigger"], run["marks"]["end"]
    i0 = max([i for i, r in enumerate(rows) if r["t"] <= t0] or [0])
    i1 = min([i for i, r in enumerate(rows) if r["t"] >= t1] or [len(rows) - 1])
    a, b = rows[i0], rows[i1]
    dt = b["t"] - a["t"]
    out = {"run": os.path.basename(rdir), "client": run["client"], "name": run["name"], "window_s": round(dt, 1),
           "wall_files_s": run.get("wall_files_s"), "wall_total_s": run.get("wall_total_s"),
           "files": run.get("files"), "bytes": run.get("bytes"), "exit": run.get("exit"), "timed_out": run.get("timed_out")}
    cpu = collections.Counter()
    io = collections.defaultdict(collections.Counter)
    per_exe = {}
    for lab, gb in b["g"].items():
        ga = a["g"].get(lab, {"cpu": 0, "rchar": 0, "wchar": 0, "rb": 0, "wb": 0})
        k = kind_of(lab)
        d = (gb["cpu"] - ga["cpu"]) / 100.0
        cpu[k] += d
        for f in ("rchar", "wchar", "rb", "wb"):
            io[k][f] += gb[f] - ga[f]
        if k in ("engine", "tray"):
            per_exe[lab] = round(d, 2)
    out["cpu_s"] = {k: round(v, 2) for k, v in cpu.items()}
    out["cpu_engine_by_exe_s"] = per_exe
    out["cpu_engine_plus_wine_s"] = round(cpu["engine"] + cpu["wine"], 2)
    cg = (b["cg"]["cpu_us"] - a["cg"]["cpu_us"]) / 1e6
    out["cpu_cgroup_s"] = round(cg, 2)
    out["cpu_sampled_coverage"] = round(sum(cpu.values()) / cg, 3) if cg > 0 else None
    out["io_engine"] = dict(io["engine"])
    out["io_engine_plus_wine"] = {f: io["engine"][f] + io["wine"][f] for f in ("rchar", "wchar", "rb", "wb")}
    out["io_cgroup"] = {"rbytes": b["cg"]["rbytes"] - a["cg"]["rbytes"], "wbytes": b["cg"]["wbytes"] - a["cg"]["wbytes"],
                        "mitm_wb": io["mitm"]["wb"]}
    # memory over the window: engine processes alive in each sample, and engine + Wine's own
    win = rows[i0:i1 + 1]
    def series(fn):
        return [fn(r) for r in win]
    def sums(r, kinds, f):
        return sum(g[f] for lab, g in r["g"].items() if kind_of(lab) in kinds)
    eng_rss = series(lambda r: sums(r, ("engine",), "rss"))
    eng_pss = series(lambda r: sums(r, ("engine",), "pss"))
    all_rss = series(lambda r: sums(r, ("engine", "wine"), "rss"))
    all_pss = series(lambda r: sums(r, ("engine",), "pss") + sums(r, ("wine",), "rss"))
    busy = [x for x in eng_rss if x > 0]
    out["mem_mb"] = {
        "engine_rss_peak": round(max(eng_rss) / 1024, 1), "engine_rss_mean": round(statistics.mean(busy) / 1024, 1) if busy else 0,
        "engine_pss_peak": round(max(eng_pss) / 1024, 1),
        "engine_hwm_sum_peak": round(max(series(lambda r: sums(r, ("engine",), "hwm"))) / 1024, 1),
        "engine_plus_wine_rss_peak": round(max(all_rss) / 1024, 1), "engine_plus_wine_rss_mean": round(statistics.mean(all_rss) / 1024, 1),
        "cgroup_mem_peak": round(max(series(lambda r: r["cg"]["mem"])) / 1048576, 1),
    }
    n0, n1 = a["net"].get("eth0", {}), b["net"].get("eth0", {})
    out["net_eth0"] = {"tx": n1.get("tx", 0) - n0.get("tx", 0), "rx": n1.get("rx", 0) - n0.get("rx", 0),
                       "txp": n1.get("txp", 0) - n0.get("txp", 0)}
    out["flows"] = {k: flows.get(k) for k in ("requests", "req_body", "resp_body", "req_hdr", "resp_hdr")}
    out["flows_status"] = flows.get("status")
    out["flows_endpoints"] = flows.get("endpoints", [])[:8]
    # sampled engine CPU peak rate (cores) over any 10 s span: shows how much parallelism it used
    best = 0.0
    ek = [sums(r, ("engine",), "cpu") for r in win]
    for i in range(len(win)):
        for j in range(i + 1, len(win)):
            if win[j]["t"] - win[i]["t"] >= 10:
                best = max(best, (ek[j] - ek[i]) / 100.0 / (win[j]["t"] - win[i]["t"]))
                break
    out["engine_cpu_peak_cores_10s"] = round(best, 2)
    if out["wall_total_s"]:
        out["engine_cpu_mean_cores"] = round(cpu["engine"] / out["wall_total_s"], 3)
    return out


def med(xs):
    xs = [x for x in xs if x is not None]
    return statistics.median(xs) if xs else None


def main():
    d = sys.argv[1]
    res = []
    for rd in sorted(glob.glob(os.path.join(d, "*-*/"))):
        if os.path.exists(os.path.join(rd, "run.json")):
            try:
                res.append(analyze(rd.rstrip("/")))
            except Exception as e:     # a half-finished run
                print("skip", rd, e, file=sys.stderr)
    if "--json" in sys.argv:
        json.dump(res, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1)
    for r in res:
        m = r["mem_mb"]
        print(f"{r['client']:8s} {r['name']:16s} wall={r['wall_total_s']}s (files {r['wall_files_s']}s) "
              f"cpu eng={r['cpu_s'].get('engine',0)} wine={r['cpu_s'].get('wine',0)} tray={r['cpu_s'].get('tray',0)} "
              f"rss peak={m['engine_rss_peak']} mean={m['engine_rss_mean']} MB  "
              f"io r={r['io_engine'].get('rchar',0)/1e6:.0f}MB w={r['io_engine'].get('wchar',0)/1e6:.0f}MB "
              f"net tx={r['net_eth0']['tx']/1e6:.1f}MB rx={r['net_eth0']['rx']/1e6:.1f}MB req={r['flows']['requests']} "
              f"cov={r['cpu_sampled_coverage']}")


if __name__ == "__main__":
    main()
