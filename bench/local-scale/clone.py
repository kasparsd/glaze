# Clone files with APFS clonefile(2): `python3 -I clone.py <plan.tsv>`, one "<dst>\t<src>" per line.
# A clone is a new inode that shares the source's data blocks, so a million files cost metadata.
# Node has no clonefile binding (its COPYFILE_FICLONE falls back to a real copy on macOS).
import ctypes
import sys

libc = ctypes.CDLL("libc.dylib", use_errno=True)
libc.clonefile.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_uint32]

done = 0
with open(sys.argv[1], "rb") as plan:
    for line in plan:
        dst, src = line.rstrip(b"\n").split(b"\t")
        if libc.clonefile(src, dst, 0) != 0:
            err = ctypes.get_errno()
            sys.exit(f"clonefile {dst!r} <- {src!r} failed: errno {err} (APFS volume needed)")
        done += 1
print(done)
