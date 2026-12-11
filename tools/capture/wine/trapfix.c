/*
 * trapfix: let Wine see memory faults correctly under user-mode CPU emulation.
 *
 * Under QEMU user mode or Rosetta (x86 containers on Apple Silicon), a SIGSEGV from a memory
 * fault arrives without the x86 trap number a real kernel puts in the signal context. Wine's
 * segv_handler (dlls/ntdll/unix/signal_i386.c and signal_x86_64.c, every version from 6.0 to 9.0)
 * switches on that trap number, logs "Got unexpected trap -1" and raises
 * EXCEPTION_ILLEGAL_INSTRUCTION, which no Windows handler expects. The Backblaze installer reads
 * a NULL pointer inside a __try block (wcslen(NULL)), so it dies there instead of carrying on.
 *
 * This library wraps the SIGSEGV handler Wine installs. For a fault whose si_code says it was a
 * memory fault (SEGV_MAPERR / SEGV_ACCERR) and whose trap number isn't the page-fault one, it
 * writes trap 14 and an error code like the kernel's: bit 1 for a write, bit 4 for an
 * instruction fetch. It tells them apart by asking the kernel whether the address is readable
 * (write() to a pipe fails with EFAULT if not) and whether it equals the instruction pointer.
 *
 * Built for i386 and x86_64 and loaded with LD_PRELOAD=/usr/local/$LIB/trapfix.so.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <signal.h>
#include <stdint.h>
#include <string.h>
#include <ucontext.h>
#include <unistd.h>

#define TRAP_PAGEFLT 14
#define ERR_WRITE 0x2
#define ERR_FETCH 0x10

typedef void (*handler_t)(int, siginfo_t *, void *);
typedef int (*sigaction_t)(int, const struct sigaction *, struct sigaction *);

static handler_t wine_segv;
static int probe[2] = {-1, -1};

static int readable(const void *addr)
{
    if (probe[1] < 0) return 0;
    int saved = errno;
    ssize_t n = write(probe[1], addr, 1);
    char c;
    if (n == 1) (void)!read(probe[0], &c, 1);
    errno = saved;
    return n == 1;
}

static void segv_wrapper(int sig, siginfo_t *si, void *ctx)
{
    ucontext_t *uc = ctx;
    greg_t *g = uc->uc_mcontext.gregs;
    if ((si->si_code == SEGV_MAPERR || si->si_code == SEGV_ACCERR) && g[REG_TRAPNO] != TRAP_PAGEFLT)
    {
#ifdef __x86_64__
        uintptr_t ip = (uintptr_t)g[REG_RIP];
#else
        uintptr_t ip = (uintptr_t)g[REG_EIP];
#endif
        greg_t err = 0;
        if ((uintptr_t)si->si_addr == ip) err |= ERR_FETCH;
        else if (readable(si->si_addr)) err |= ERR_WRITE;
        if (si->si_code == SEGV_ACCERR) err |= 0x1; /* page present */
        g[REG_TRAPNO] = TRAP_PAGEFLT;
        g[REG_ERR] = err;
    }
    wine_segv(sig, si, ctx);
}

int sigaction(int sig, const struct sigaction *act, struct sigaction *old)
{
    static sigaction_t real;
    if (!real) real = (sigaction_t)dlsym(RTLD_NEXT, "sigaction");
    if (sig == SIGSEGV && act && (act->sa_flags & SA_SIGINFO) && act->sa_sigaction != segv_wrapper)
    {
        if (probe[1] < 0) (void)!pipe(probe);
        struct sigaction wrapped = *act;
        wine_segv = act->sa_sigaction;
        wrapped.sa_sigaction = segv_wrapper;
        return real(sig, &wrapped, old);
    }
    return real(sig, act, old);
}
