// A VapourSynth script is a Python program, often from a stranger, and its
// plugins are machine code. What keeps them from harm is not that Viddy looks at
// them but that the kernel refuses what they have no need of:
//
// - Files (Landlock): only what programs are made of (/usr and the like),
//   Python's packages and the folder of the scripts can be read. Nothing else of
//   the user's can, and nothing at all can be written, made, renamed or deleted.
// - The rest (seccomp): no sockets of any kind, so no network, no D-Bus and no
//   windows; no signals to other programs, nor a look into their memory; no
//   changing whose a file is or who may read it, which Landlock leaves open; and,
//   once Python runs, no other programs.
// - It begins without our environment (which may hold keys), our open files and
//   the terminal, and it can't gain rights (no_new_privs).
//
// What is left open: the graphics card, as many plugins work on it, and how much
// of the processor and the memory is used (the kernel ends it first if that runs
// out). A hole in the kernel or in a graphics driver would be a way out.
//
// It needs Landlock as of Linux 6.2 (its third version: before that, files could
// be cut short). Without it nothing is run.

#include "sandbox.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/landlock.h>
#include <linux/seccomp.h>
#include <sched.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

// (Newer than the headers Viddy may be built with. These are the same everywhere.)
#define NR_io_uring_setup 425
#define NR_io_uring_enter 426
#define NR_io_uring_register 427
#define NR_open_tree 428
#define NR_move_mount 429
#define NR_fsopen 430
#define NR_fsconfig 431
#define NR_fsmount 432
#define NR_fspick 433
#define NR_pidfd_open 434
#define NR_clone3 435
#define NR_close_range 436
#define NR_pidfd_getfd 438
#define NR_process_madvise 440
#define NR_mount_setattr 442
#define NR_landlock_create_ruleset 444
#define NR_landlock_add_rule 445
#define NR_landlock_restrict_self 446
#define NR_process_mrelease 448
#define NR_fchmodat2 452
#define NR_setxattrat 463
#define NR_removexattrat 466
#define NR_open_tree_attr 467
#define NR_file_setattr 469

#if defined(__x86_64__)
#define ARCH AUDIT_ARCH_X86_64
#elif defined(__aarch64__)
#define ARCH AUDIT_ARCH_AARCH64
#else
#error "the sandbox does not know this processor's system calls"
#endif

namespace sandbox {
namespace {

// ------------------------------------------------------------------ Landlock

struct Ruleset {
    uint64_t files, network, scoped;
};
struct __attribute__((packed)) Beneath {
    uint64_t allowed;
    int32_t parent;
};

const uint64_t RUN = 1 << 0, WRITE = 1 << 1, READ = 1 << 2, LIST = 1 << 3;
// All there is to files in the third version, and what the fifth added.
const uint64_t ALL_OF_3 = (1 << 15) - 1, DEVICE = 1 << 15;

int add(int rules, int fd, uint64_t allowed) {
    Beneath b{allowed, fd};
    return (int)syscall(NR_landlock_add_rule, rules, 1 /* a path and below */, &b, 0);
}

// (What is not there needs no rule.)
bool allow(int rules, const std::string& path, uint64_t allowed) {
    int fd = open(path.c_str(), O_PATH | O_CLOEXEC);
    if (fd < 0) return true;
    struct stat s;
    bool ok = !fstat(fd, &s);
    if (ok && !S_ISDIR(s.st_mode)) allowed &= ~LIST;
    ok = ok && !add(rules, fd, allowed);
    close(fd);
    return ok;
}

// Those in a folder whose names begin so.
std::vector<std::string> in(const std::string& dir, const char* start) {
    std::vector<std::string> out;
    if (DIR* d = opendir(dir.c_str())) {
        while (dirent* e = readdir(d))
            if (!strncmp(e->d_name, start, strlen(start)) && e->d_name[0] != '.')
                out.push_back(dir + "/" + e->d_name);
        closedir(d);
    }
    return out;
}

int landlock(const Request& r, std::string& why) {
    const long version = syscall(NR_landlock_create_ruleset, nullptr, 0, 1 /* which version */);
    if (version < 3) {
        why = "Scripts can't be shut in on this system, so they are not run: that needs "
              "Linux 6.2 or newer with Landlock";
        return -1;
    }
    Ruleset want{ALL_OF_3, 0, 0};
    const uint64_t device = version >= 5 ? DEVICE : 0;
    want.files |= device;
    // (Sockets can't be had as it is: these come on top.)
    if (version >= 4) want.network = 3;
    if (version >= 6) want.scoped = 3;
    const size_t size = version >= 6 ? 24 : version >= 4 ? 16 : 8;
    const int rules = (int)syscall(NR_landlock_create_ruleset, &want, size, 0);
    if (rules < 0) {
        why = std::string("Scripts can't be shut in: ") + strerror(errno);
        return -1;
    }
    bool ok = true;
    const uint64_t use = RUN | READ | LIST, see = READ | LIST;
    for (const char* p : {"/usr", "/bin", "/lib", "/lib32", "/lib64", "/opt", "/nix/store",
                          "/gnu/store", "/run/opengl-driver"})
        ok = ok && allow(rules, p, use);
    // (Not all of /etc: some programs keep passwords there.)
    for (const char* p :
         {"/etc/ld.so.cache", "/etc/ld.so.conf", "/etc/ld.so.conf.d", "/etc/alternatives",
          "/etc/localtime", "/etc/fonts", "/etc/vulkan", "/etc/OpenCL", "/etc/glvnd", "/etc/drirc",
          "/etc/python3", "/etc/vapoursynth", "/proc/cpuinfo", "/proc/meminfo", "/proc/stat",
          "/proc/filesystems", "/proc/devices", "/proc/modules", "/proc/driver/nvidia",
          "/proc/sys/vm", "/sys/devices", "/sys/dev", "/sys/class", "/sys/bus", "/sys/module",
          "/sys/fs/cgroup"})
        ok = ok && allow(rules, p, see);
    for (const char* p : {"/dev/null", "/dev/zero", "/dev/full", "/dev/random", "/dev/urandom"})
        ok = ok && allow(rules, p, READ | WRITE | device);
    // The graphics card. (Not the nodes that set the screens' modes.)
    ok = ok && allow(rules, "/dev/dri", LIST);
    std::vector<std::string> cards = in("/dev/dri", "renderD");
    for (const std::string& p : in("/dev", "nvidia")) cards.push_back(p);
    cards.push_back("/dev/kfd");
    for (const std::string& p : cards) ok = ok && allow(rules, p, READ | WRITE | LIST | device);
    // Python's packages and VapourSynth's plugins of this user.
    const char* home = getenv("HOME");
    if (home && *home == '/') {
        const std::string h = home;
        std::vector<std::string> own = in(h + "/.local/lib", "python3");
        for (const char* p : {"/.config/vapoursynth", "/.local/lib/vapoursynth",
                              "/.local/share/vapoursynth", "/.local/share/uv/python"})
            own.push_back(h + p);
        for (const std::string& p : own) ok = ok && allow(rules, p, use);
    }
    if (!r.home.empty()) ok = ok && allow(rules, r.home, use);
    ok = ok && allow(rules, r.folder, use);
    if (!ok) {
        why = std::string("Scripts can't be shut in: ") + strerror(errno);
        close(rules);
        return -1;
    }
    return rules;
}

// ------------------------------------------------------------------- seccomp

struct Calls {
    std::vector<sock_filter> code;
    // Where the program's own number has to be put in.
    std::vector<size_t> own;

    void put(uint16_t op, uint32_t k, uint8_t yes = 0, uint8_t no = 0) {
        code.push_back({op, yes, no, k});
    }
    void answer(int error) { put(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | (uint32_t)error); }
    void load(size_t at) { put(BPF_LD | BPF_W | BPF_ABS, (uint32_t)at); }
    // (The low half, which is first on both.)
    void argument(int i) { load(offsetof(seccomp_data, args) + 8 * (size_t)i); }
    void number() { load(offsetof(seccomp_data, nr)); }

    Calls() {
        load(offsetof(seccomp_data, arch));
        put(BPF_JMP | BPF_JEQ | BPF_K, ARCH, 1, 0);
        put(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS);
        number();
#ifdef __x86_64__
        // The same calls by other numbers (x32).
        put(BPF_JMP | BPF_JGE | BPF_K, 0x40000000, 0, 1);
        answer(ENOSYS);
#endif
    }
    void refuse(long nr, int error = EPERM) {
        put(BPF_JMP | BPF_JEQ | BPF_K, (uint32_t)nr, 0, 1);
        answer(error);
    }
    // Unless it is about this program itself (or about 0, if that is the same).
    void only_self(long nr, bool zero) {
        put(BPF_JMP | BPF_JEQ | BPF_K, (uint32_t)nr, 0, zero ? 5 : 4);
        argument(0);
        if (zero) put(BPF_JMP | BPF_JEQ | BPF_K, 0, 1, 0);
        own.push_back(code.size());
        put(BPF_JMP | BPF_JEQ | BPF_K, 0, 0, 1);
        put(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
        answer(EPERM);
    }
    // If that argument has any of these bits.
    void refuse_bits(long nr, int arg, uint32_t bits) {
        put(BPF_JMP | BPF_JEQ | BPF_K, (uint32_t)nr, 0, 4);
        argument(arg);
        put(BPF_JMP | BPF_JSET | BPF_K, bits, 0, 1);
        answer(EPERM);
        number();
    }
    void refuse_value(long nr, int arg, uint32_t value) {
        put(BPF_JMP | BPF_JEQ | BPF_K, (uint32_t)nr, 0, 4);
        argument(arg);
        put(BPF_JMP | BPF_JEQ | BPF_K, value, 0, 1);
        answer(EPERM);
        number();
    }
    void end() { put(BPF_RET | BPF_K, SECCOMP_RET_ALLOW); }
};

Calls calls() {
    Calls c;
    for (long nr : {
             // Talking to anyone: the network, D-Bus, X11, Wayland.
             (long)__NR_socket, (long)__NR_connect, (long)__NR_bind, (long)__NR_listen,
             (long)__NR_accept, (long)__NR_accept4,
             // Other programs: their memory, files and signals.
             (long)__NR_ptrace, (long)__NR_process_vm_readv, (long)__NR_process_vm_writev,
             (long)__NR_kcmp, (long)__NR_tkill, (long)__NR_rt_sigqueueinfo,
             (long)__NR_rt_tgsigqueueinfo, (long)NR_pidfd_open, (long)NR_pidfd_getfd,
             (long)NR_process_madvise, (long)NR_process_mrelease, (long)__NR_migrate_pages,
             (long)__NR_move_pages, (long)__NR_shmget, (long)__NR_shmat, (long)__NR_shmctl,
             (long)__NR_msgget, (long)__NR_msgsnd, (long)__NR_msgrcv, (long)__NR_msgctl,
             (long)__NR_semget, (long)__NR_semop, (long)__NR_semctl, (long)__NR_mq_open,
             (long)__NR_mq_unlink,
             // About files, what Landlock does not ask about.
             (long)__NR_fchmod, (long)__NR_fchmodat, (long)NR_fchmodat2, (long)__NR_fchown,
             (long)__NR_fchownat, (long)__NR_utimensat, (long)__NR_setxattr,
             (long)__NR_lsetxattr, (long)__NR_fsetxattr, (long)__NR_removexattr,
             (long)__NR_lremovexattr, (long)__NR_fremovexattr, (long)NR_setxattrat,
             (long)NR_removexattrat, (long)NR_file_setattr, (long)__NR_name_to_handle_at,
             (long)__NR_open_by_handle_at, (long)__NR_inotify_add_watch, (long)__NR_fanotify_init,
#ifdef __x86_64__
             (long)__NR_chmod, (long)__NR_chown, (long)__NR_lchown, (long)__NR_utime,
             (long)__NR_utimes, (long)__NR_futimesat,
#endif
             // The system: what an ordinary program has no need of, and where
             // the kernel's holes have been.
             (long)NR_io_uring_setup, (long)NR_io_uring_enter, (long)NR_io_uring_register,
             (long)__NR_bpf, (long)__NR_perf_event_open, (long)__NR_userfaultfd, (long)__NR_add_key,
             (long)__NR_request_key, (long)__NR_keyctl, (long)__NR_unshare, (long)__NR_setns,
             (long)__NR_mount, (long)__NR_umount2, (long)__NR_pivot_root, (long)__NR_chroot,
             (long)NR_open_tree, (long)NR_open_tree_attr, (long)NR_move_mount, (long)NR_fsopen,
             (long)NR_fsconfig, (long)NR_fsmount, (long)NR_fspick, (long)NR_mount_setattr,
             (long)__NR_swapon, (long)__NR_swapoff, (long)__NR_reboot, (long)__NR_kexec_load,
             (long)__NR_init_module, (long)__NR_finit_module, (long)__NR_delete_module,
             (long)__NR_acct, (long)__NR_quotactl, (long)__NR_syslog, (long)__NR_personality,
             (long)__NR_settimeofday, (long)__NR_clock_settime, (long)__NR_adjtimex,
             (long)__NR_clock_adjtime, (long)__NR_sethostname, (long)__NR_setdomainname,
             (long)__NR_vhangup,
         })
        c.refuse(nr);
    // (The C library then asks by clone, whose flags can be seen.)
    c.refuse(NR_clone3, ENOSYS);
    c.refuse_bits(__NR_clone, 0, 0x7e020080 /* namespaces */);
    // (Typing into a terminal.)
    c.refuse_value(__NR_ioctl, 1, 0x5412);
    c.refuse_value(__NR_ioctl, 1, 0x541c);
    c.only_self(__NR_kill, false);
    c.only_self(__NR_tgkill, false);
    c.only_self(__NR_prlimit64, true);
    c.end();
    return c;
}

}  // namespace

std::vector<sock_filter> no_programs() {
    Calls c;
    c.refuse(__NR_execve);
    c.refuse(__NR_execveat);
#ifdef __x86_64__
    c.refuse(__NR_fork);
    c.refuse(__NR_vfork);
#endif
    // (So that it always ends with Viddy.)
    c.refuse_value(__NR_prctl, 0, PR_SET_PDEATHSIG);
    // Threads, and nothing but.
    c.put(BPF_JMP | BPF_JEQ | BPF_K, __NR_clone, 0, 3);
    c.argument(0);
    c.put(BPF_JMP | BPF_JSET | BPF_K, CLONE_THREAD, 1, 0);
    c.answer(EPERM);
    c.end();
    return c.code;
}

pid_t start(const Request& r, std::string& why) {
    const int rules = landlock(r, why);
    if (rules < 0) return -1;
    Calls filter = calls();
    sock_fprog program{(unsigned short)filter.code.size(), filter.code.data()};

    const char* home = getenv("HOME");
    std::vector<std::string> env = {
        "PATH=/usr/local/bin:/usr/bin:/bin",
        "LANG=C.UTF-8",
        "PYTHONDONTWRITEBYTECODE=1",
        std::string("HOME=") + (home ? home : "/"),
    };
    std::vector<char*> envp;
    for (std::string& e : env) envp.push_back(&e[0]);
    envp.push_back(nullptr);
    // (-P: its own modules come before any of that name in the folder.)
    std::string args[] = {r.python, "-P", "-c", r.code};
    char* argv[] = {&args[0][0], &args[1][0], &args[2][0], &args[3][0], nullptr};
    const int nothing = open("/dev/null", O_RDWR | O_CLOEXEC);
    const pid_t parent = getpid();
    sigset_t none;
    sigemptyset(&none);

    const pid_t pid = nothing < 0 ? -1 : fork();
    if (pid) {
        if (pid < 0) why = std::string("Python can't be started: ") + strerror(errno);
        close(rules);
        if (nothing >= 0) close(nothing);
        return pid;
    }

    // Only plain system calls from here: other threads may have held any lock.
    const auto give_up = [](int fd, const char* what) {
        (void)!write(fd, what, strlen(what));
        _exit(1);
    };
    setsid();
    prctl(PR_SET_PDEATHSIG, SIGKILL);
    if (getppid() != parent) _exit(1);
    for (int s = 1; s < 32; s++) signal(s, SIG_DFL);
    sigprocmask(SIG_SETMASK, &none, nullptr);
    // (Out of the way of 0 to 4 first.)
    const int talk = fcntl(r.talk, F_DUPFD_CLOEXEC, 10);
    const int pictures = fcntl(r.pictures, F_DUPFD_CLOEXEC, 10);
    const int lock = fcntl(rules, F_DUPFD_CLOEXEC, 10);
    const int null = fcntl(nothing, F_DUPFD_CLOEXEC, 10);
    for (int i = 0; i < 3; i++) dup2(null, i);
    if (dup2(talk, 3) != 3 || dup2(pictures, 4) != 4) _exit(1);
    // If memory runs out, it goes before anything else.
    const int oom = open("/proc/self/oom_score_adj", O_WRONLY | O_CLOEXEC);
    if (oom >= 0) (void)!write(oom, "1000", 4);
    const rlimit zero{0, 0};
    setrlimit(RLIMIT_CORE, &zero);
    if (chdir(r.folder.c_str())) give_up(3, "EThe folder of the scripts can't be opened");

    const int self = open("/proc/self", O_PATH | O_CLOEXEC);
    if (self >= 0) add(lock, self, READ | LIST);
    const pid_t own = getpid();
    for (size_t i : filter.own) filter.code[i].k = (uint32_t)own;
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) ||
        syscall(NR_landlock_restrict_self, lock, 0))
        give_up(3, "EScripts can't be shut in on this system, so they are not run");
    // (Every other file open here, whether or not it is marked to be closed.)
    if (syscall(NR_close_range, 5, ~0u, 0))
        give_up(3, "EScripts can't be shut in on this system, so they are not run");
    if (prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program))
        give_up(3, "EScripts can't be shut in on this system, so they are not run");
    execve(argv[0], argv, envp.data());
    give_up(3, "EPython can't be started");
    _exit(1);
}

}  // namespace sandbox
