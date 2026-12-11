"""Stop Wine's x86_64 unix code from loading segment selectors Rosetta can't load.

Rosetta can't load selector 0x2b (GDT index 5): "rosetta error: invalid gdt selector index 5".
Wine 9 (dlls/ntdll/unix/signal_x86_64.c) loads it in two places on Linux:

1. `leave_handler`, at the end of every signal handler, writes it to %ds and %es. In 64-bit
   mode the CPU ignores %ds and %es, so those two loads are dropped.
2. The two `iretq` in the syscall return path, below.

iretq reloads %cs and %ss from the frame (%ss = 0x2b, GDT index 5). Rosetta can't load that
selector ("rosetta error: invalid gdt selector index 5"), so every exception handed back to
64-bit Windows code (a caught C++ exception, an NtContinue) kills the thread under Rosetta.

A 64-bit process is already in its 64-bit %cs and %ss, so the same return can be done without
touching segment registers. The frame at %rsp is: rip, cs, rflags, rsp, ss. The sequence below
keeps every general register: it copies rip and rflags just below the target stack (Win64 has no
red zone, and the existing fast path also pushes onto the user stack), switches to it, then
popfq; ret.
"""
import sys

path = sys.argv[1]
src = open(path).read()
needle = '"iretq\\n"'
replacement = (
    '"pushq %rax\\n\\t"'
    '"movq 0x20(%rsp),%rax\\n\\t"'   # target rsp (frame +0x18, +8 for the pushed rax)
    '"leaq -16(%rax),%rax\\n\\t"'
    '"pushq 0x8(%rsp)\\n\\t"'        # rip (frame +0, +8 rax; push reads its operand before %rsp moves)
    '"popq 8(%rax)\\n\\t"'
    '"pushq 0x18(%rsp)\\n\\t"'       # rflags (frame +0x10, +8 rax)
    '"popq (%rax)\\n\\t"'
    '"xchgq %rax,(%rsp)\\n\\t"'      # restore rax; leave the new stack pointer on top
    '"popq %rsp\\n\\t"'
    '"popfq\\n\\t"'
    '"ret\\n"'
)
count = src.count(needle)
if count != 2:
    sys.exit(f"expected 2 iretq in {path}, found {count}")
src = src.replace(needle, replacement)
for seg in ("ds", "es"):
    load = f'    __asm__ volatile( "movw %0,%%{seg}" :: "r" (ds64_sel) );\n'
    if src.count(load) != 1:
        sys.exit(f"expected one %{seg} load in leave_handler of {path}")
    src = src.replace(load, f"    /* %{seg} is ignored in 64-bit mode; loading 0x2b breaks Rosetta */\n")
open(path, "w").write(src)
print(f"patched {count} iretq and the %ds/%es loads in {path}")
