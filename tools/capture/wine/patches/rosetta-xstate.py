"""Keep the xsave header's xfeatures that Rosetta put in a signal frame.

Rosetta checks, on rt_sigreturn, that the frame's xsave header still has exactly the feature
bits it wrote, and aborts the process otherwise:
  assertion failed [x86_avx_state_ptr->xsave_header.xfeatures == kSupportedXFeatureBits]
  (ThreadContextSignals.cpp:414 rt_sigreturn)

Wine 9 (dlls/ntdll/unix/signal_x86_64.c) points the CONTEXT's XState straight at the frame's
xsave area (context_init_xstate in save_context), and code that rewrites the context sets
XState.Mask (= xfeatures) to only the bits it fills in, for example 4 (AVX) or 0. That kills
the process when the signal returns: bzserv dies a few seconds after it starts, and the .NET
4.8 installer dies the same way.

save_context now records the frame's xfeatures and restore_context writes it back. If Wine
cleared the AVX bit (upper halves in their initial state), the YMM area is zeroed first, so
keeping the bit loads zeros, which is what a cleared bit means.
"""
import sys

path = sys.argv[1]
src = open(path).read()
edits = [
    ("    CONTEXT_EX c_ex;\n    ULONG64 host_compaction_mask;\n};",
     "    CONTEXT_EX c_ex;\n    ULONG64 host_compaction_mask;\n    ULONG64 host_xfeatures;\n};"),
    ("            xcontext->host_compaction_mask = xs->CompactionMask;\n",
     "            xcontext->host_compaction_mask = xs->CompactionMask;\n"
     "            xcontext->host_xfeatures = xs->Mask;\n"),
    ("    if ((cpu_info.ProcessorFeatureBits & CPU_FEATURE_AVX) && (xs = XState_sig(FPU_sig(sigcontext))))\n"
     "        xs->CompactionMask = xcontext->host_compaction_mask;\n",
     "    if ((cpu_info.ProcessorFeatureBits & CPU_FEATURE_AVX) && (xs = XState_sig(FPU_sig(sigcontext))))\n"
     "    {\n"
     "        if (!(xs->Mask & XSTATE_MASK_GSSE)) memset( &xs->YmmContext, 0, sizeof(xs->YmmContext) );\n"
     "        xs->Mask = xcontext->host_xfeatures;\n"
     "        xs->CompactionMask = xcontext->host_compaction_mask;\n"
     "    }\n"),
]
for old, new in edits:
    n = src.count(old)
    if n != 1:
        sys.exit(f"expected 1 match in {path}, found {n}: {old[:60]!r}")
    src = src.replace(old, new)
open(path, "w").write(src)
