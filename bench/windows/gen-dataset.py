#!/usr/bin/env python3
"""Deterministic benchmark data sets for the Windows comparison (bench/windows/README.md).

Same seed, same bytes, on any machine: the content comes from SHAKE-256 and from
random.Random(<str seed>) (both stable across Python 3 versions), file times are fixed, and the
tar is written in sorted order with fixed owner and mode. Both clients get the SAME tar file.

  gen-dataset.py OUTDIR                     # every set the plan needs
  gen-dataset.py OUTDIR --only tiny-r1      # one set

Sets (name = <kind>-r<rep>; a different rep is a different seed, so nothing dedups):
  tiny   20,000 files of 1-4 KiB text-like content in 200 directories      (about 50 MB)
  docs   1,500 files of 4-200 KiB (txt/json/md/py/rs/csv/html), compressible (about 80 MB)
  media  30 incompressible files of 1-6 MiB (.jpg/.mp4)                     (about 100 MB)
  large  large-a: one 40,000,000 B file (above the 15,000,000 B batch limit, below 100 MiB: one
         vault upload) and large-b: one 130,000,000 B file (above 100 MiB: 10 MiB parts)
  incr   an overlay for tiny-r1/docs-r1/large-r1: changed, added and deleted files, plus
         incr.delete (paths to remove) and the changed 40 MB file

Every tar holds a top directory named like the set (tiny-r1/...), so extracting several into one
folder never collides. A manifest <name>.json next to each tar lists files, bytes and the SHA-256
of the tar. File extensions avoid the official client's global excludes (exe, dll, log, iso, ...).
"""
import argparse, hashlib, io, json, os, random, sys, tarfile

MTIME = 1_790_000_000        # 2026-09-21, before "now" on the test machines
MTIME_CHANGED = 1_796_900_000

WORDS = ("backup restore archive volume client server upload chunk batch vault digest cipher "
         "stream window folder record update config module header buffer thread socket request "
         "response token session account profile index catalog manifest storage network latency "
         "bandwidth compress checksum version snapshot incremental schedule throttle priority "
         "summary invoice report meeting project budget quarter revenue customer contract draft "
         "photo holiday family recipe garden travel notes todo draft final review approve").split()


def rbytes(seed: str, n: int) -> bytes:
    return hashlib.shake_256(seed.encode()).digest(n)


def text(rng: random.Random, n: int) -> bytes:
    out, size = [], 0
    while size < n:
        line = " ".join(rng.choice(WORDS) for _ in range(rng.randrange(6, 16)))
        if rng.random() < 0.3:
            line += " %d" % rng.randrange(1_000_000)
        line += "\n"
        out.append(line)
        size += len(line)
    return "".join(out).encode()[:n]


def json_doc(rng: random.Random, n: int) -> bytes:
    rows, size = [], 2
    while size < n:
        r = {"id": rng.randrange(10**9), "name": rng.choice(WORDS), "tags": [rng.choice(WORDS) for _ in range(3)],
             "value": round(rng.random() * 1000, 3), "ok": rng.random() < 0.9}
        s = json.dumps(r)
        rows.append(s)
        size += len(s) + 2
    return ("[" + ",\n".join(rows) + "]").encode()[:n]


def source(rng: random.Random, n: int, lang: str) -> bytes:
    out, size, i = [], 0, 0
    while size < n:
        i += 1
        w = [rng.choice(WORDS) for _ in range(3)]
        if lang == "py":
            s = f"def {w[0]}_{i}({w[1]}, {w[2]}=None):\n    \"\"\"{w[0]} {w[1]}.\"\"\"\n    return {w[1]} or {rng.randrange(1000)}\n\n"
        else:
            s = f"pub fn {w[0]}_{i}({w[1]}: u32) -> u32 {{\n    // {w[1]} {w[2]}\n    {w[1]}.wrapping_add({rng.randrange(1000)})\n}}\n\n"
        out.append(s)
        size += len(s)
    return "".join(out).encode()[:n]


def csv_doc(rng: random.Random, n: int) -> bytes:
    out, size = ["id,name,qty,price,note\n"], 24
    while size < n:
        s = "%d,%s,%d,%.2f,%s\n" % (rng.randrange(10**7), rng.choice(WORDS), rng.randrange(500), rng.random() * 99, rng.choice(WORDS))
        out.append(s)
        size += len(s)
    return "".join(out).encode()[:n]


class Tar:
    def __init__(self, path):
        self.path = path
        self.tf = tarfile.open(path, "w", format=tarfile.PAX_FORMAT)
        self.files = 0
        self.bytes = 0
        self.dirs = set()

    def add(self, name: str, data: bytes, mtime: int = MTIME):
        d = os.path.dirname(name)
        parts = d.split("/") if d else []
        for i in range(1, len(parts) + 1):
            p = "/".join(parts[:i])
            if p not in self.dirs:
                self.dirs.add(p)
                ti = tarfile.TarInfo(p)
                ti.type, ti.mode, ti.mtime = tarfile.DIRTYPE, 0o755, MTIME
                self.tf.addfile(ti)
        ti = tarfile.TarInfo(name)
        ti.size, ti.mode, ti.mtime = len(data), 0o644, mtime
        self.tf.addfile(ti, io.BytesIO(data))
        self.files += 1
        self.bytes += len(data)

    def close(self):
        self.tf.close()
        h = hashlib.sha256()
        with open(self.path, "rb") as f:
            for blk in iter(lambda: f.read(1 << 20), b""):
                h.update(blk)
        return h.hexdigest()


def gen_tiny(t: Tar, top: str, rep: int, only=None):
    rng = random.Random(f"tiny-{rep}")
    for i in range(20_000):
        n = rng.randrange(1024, 4097)
        c = text(rng, n)
        name = f"{top}/d{i % 200:03d}/f{i:05d}.txt"
        if only is None or name in only:
            t.add(name, c)


def gen_docs(t: Tar, top: str, rep: int, only=None):
    rng = random.Random(f"docs-{rep}")
    kinds = ["txt", "json", "md", "py", "rs", "csv", "html"]
    for i in range(1_500):
        n = int(4096 * (50 ** rng.random()))        # 4 KiB .. 200 KiB, log-uniform
        k = kinds[i % len(kinds)]
        if k == "json": c = json_doc(rng, n)
        elif k in ("py", "rs"): c = source(rng, n, k)
        elif k == "csv": c = csv_doc(rng, n)
        elif k == "html": c = b"<html><body>\n" + text(rng, n - 30) + b"\n</body></html>\n"
        else: c = text(rng, n)
        name = f"{top}/p{i % 30:02d}/doc{i:04d}.{k}"
        if only is None or name in only:
            t.add(name, c)


def gen_media(t: Tar, top: str, rep: int, only=None):
    rng = random.Random(f"media-{rep}")
    for i in range(30):
        n = rng.randrange(1 << 20, 6 << 20)
        ext = "jpg" if i % 3 else "mp4"
        head = b"\xff\xd8\xff\xe0" if ext == "jpg" else b"\x00\x00\x00\x18ftypmp42"
        name = f"{top}/m{i % 5}/media{i:03d}.{ext}"
        if only is None or name in only:
            t.add(name, head + rbytes(f"media-{rep}-{i}", n - len(head)))


def gen_large(t: Tar, top: str, rep: int, which: str):
    n, ext = (40_000_000, "mkv") if which == "a" else (130_000_000, "mp4")
    t.add(f"{top}/large-{which}.{ext}", rbytes(f"large-{rep}-{which}", n))


def build_incr(outdir: str):
    """Overlay on rep 1: ~1% of tiny changed, 200 tiny + 20 docs added, 100 tiny deleted,
    10 docs changed, and large-a (40 MB, r1) rewritten in place."""
    top = "incr"
    t = Tar(os.path.join(outdir, "incr.tar"))
    rng = random.Random("incr-1")
    tiny_idx = list(range(20_000))
    rng.shuffle(tiny_idx)
    changed, deleted = tiny_idx[:200], tiny_idx[200:300]
    trng = random.Random("incr-tiny")
    for i in sorted(changed):
        t.add(f"tiny-r1/d{i % 200:03d}/f{i:05d}.txt", text(trng, trng.randrange(1024, 4097)), MTIME_CHANGED)
    for j in range(200):                                    # new tiny files
        t.add(f"tiny-r1/new/n{j:04d}.txt", text(trng, trng.randrange(1024, 4097)), MTIME_CHANGED)
    drng = random.Random("incr-docs")
    for i in range(10):                                     # changed docs, same names
        k = i * 7                                           # txt kind (k % 7 == 0)
        t.add(f"docs-r1/p{k % 30:02d}/doc{k:04d}.txt", text(drng, drng.randrange(8192, 90_000)), MTIME_CHANGED)
    for j in range(20):                                     # new docs
        t.add(f"docs-r1/new/note{j:03d}.md", text(drng, drng.randrange(4096, 60_000)), MTIME_CHANGED)
    t.add("large-r1/large-a.mkv", rbytes("incr-large-a", 40_000_000), MTIME_CHANGED)
    delete = [f"tiny-r1/d{i % 200:03d}/f{i:05d}.txt" for i in sorted(deleted)]
    data = ("\n".join(delete) + "\n").encode()
    t.add("incr.delete", data)
    sha = t.close()
    return {"name": "incr", "files": t.files, "bytes": t.bytes, "tar_sha256": sha, "deleted": len(delete),
            "note": "tar entries overwrite; incr.delete lists paths to remove"}


def build(outdir: str, name: str):
    kind, rep = name.rsplit("-r", 1)
    rep = int(rep)
    if kind == "large":
        # two files in one top directory, as two tars would collide on the directory entry
        t = Tar(os.path.join(outdir, f"{name}.tar"))
        gen_large(t, name, rep, "a")
        gen_large(t, name, rep, "b")
    else:
        t = Tar(os.path.join(outdir, f"{name}.tar"))
        {"tiny": gen_tiny, "docs": gen_docs, "media": gen_media}[kind](t, name, rep)
    sha = t.close()
    return {"name": name, "files": t.files, "bytes": t.bytes, "tar_sha256": sha}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("outdir")
    ap.add_argument("--only", action="append")
    ap.add_argument("--reps", type=int, default=3)
    a = ap.parse_args()
    os.makedirs(a.outdir, exist_ok=True)
    names = a.only or ([f"{k}-r{r}" for r in range(1, a.reps + 1) for k in ("tiny", "docs", "media")]
                       + ["large-r1", "large-r2", "incr"])
    for n in names:
        m = build_incr(a.outdir) if n == "incr" else build(a.outdir, n)
        with open(os.path.join(a.outdir, n + ".json"), "w") as f:
            json.dump(m, f, indent=1)
        print(f"{n:10s} {m['files']:6d} files {m['bytes']/1e6:8.1f} MB  sha256={m['tar_sha256'][:16]}", flush=True)


if __name__ == "__main__":
    main()
