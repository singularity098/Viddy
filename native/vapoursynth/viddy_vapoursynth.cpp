// VapourSynth scripts as a frei0r filter: FFmpeg runs it for playback (through
// mpv's lavfi bridge) and for export. mpv's own filter would run their Python
// inside Viddy, with all that Viddy may do. Here each runs in a program of its
// own that is shut in (sandbox.cpp), and host.py in there hands it the video.
//
// A script may look at the frames that follow, so everything is given "delay"
// frames of the video later; the caller takes that back with setpts and drops
// the first ones. What it makes may be of another size: the caller hands over
// the video in a corner of a picture large enough for both, and cuts the result
// out of it. And it may make "factor" pictures of each: then the frame rate is
// multiplied before this filter, which repeats each frame, and the repeats are
// replaced, as with RIFE.
//
// Parameters: "what" (from `Scripted` in viddy-core: see `What`), the size that
// goes in and the one that comes out, "factor", "delay", and "strict": in an
// export a script that fails ends FFmpeg, else the video goes on without it.
//
// What comes from in there is not trusted: it can't shrink the shared memory,
// and its messages are checked.

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <deque>
#include <functional>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <thread>
#include <vector>

#include "sandbox.h"

// The part of the frei0r 1.2 ABI a filter needs.
extern "C" {
typedef void* f0r_instance_t;
typedef void* f0r_param_t;
struct f0r_plugin_info_t {
    const char* name;
    const char* author;
    int plugin_type;
    int color_model;
    int frei0r_version;
    int major_version;
    int minor_version;
    int num_params;
    const char* explanation;
};
struct f0r_param_info_t {
    const char* name;
    int type;
    const char* explanation;
};
}

#define API extern "C" __attribute__((visibility("default")))

namespace {

using Clock = std::chrono::steady_clock;

// (host.py, as CMake puts it here.)
const char HOST[] = {
#include "host.inc"
    0};

// Scripts that load large networks take a while; one that hangs is given up on.
const auto TO_LOAD = std::chrono::seconds(60);
const auto TO_DRAW = std::chrono::seconds(20);
// A seek ends the filter and begins another: the script is kept that long.
const auto KEPT = std::chrono::seconds(10);

// How many of the frames behind are for looking ahead; the others are drawn at
// the same time.
const int AHEAD = 6;
// How far back it can look from the oldest that is being drawn.
const int BACK = 12;
const int IN_SLOTS = 3;
const int MOST_FACTOR = 4;
const int LARGEST = 16384;
// Between one run of frames and the next, so that none are taken for others.
const int64_t GAP = 100;

struct Trouble {
    std::string why;
};

// ----------------------------------------------------- the last that went wrong

std::mutex trouble_lock;
std::string trouble;

// Fit to be shown: what a script says may hold anything.
std::string readable(const std::string& s) {
    std::string out;
    for (unsigned char c : s.substr(0, 400))
        out += c < 32 || c == 127 ? ' ' : (char)c;
    return out;
}

// -------------------------------------------- what to run, as viddy-core says it

struct What {
    std::string python, home, folder, script, num, den;
    bool valid = false;

    // In hexadecimal, so that no name is taken for part of the filters: the
    // fields in this order, and last what tells versions of the file apart.
    explicit What(const std::string& hex) {
        std::string all;
        for (size_t i = 0; i + 1 < hex.size(); i += 2)
            all += (char)strtol(hex.substr(i, 2).c_str(), nullptr, 16);
        std::vector<std::string> f(1);
        for (char c : all) {
            if (c)
                f.back() += c;
            else
                f.emplace_back();
        }
        if (f.size() != 7) return;
        python = f[0], home = f[1], folder = f[2], script = f[3], num = f[4], den = f[5];
        valid = true;
    }
};

// ---------------------------------------------------------- a script that runs

struct Host {
    const std::string key;
    pid_t pid = -1;
    int talk = -1, memory = -1;
    int w, h;
    int64_t ow = 0, oh = 0, num = 0, den = 0;
    // Once laid out.
    uint8_t* map = nullptr;
    size_t size = 0;
    size_t in_pitch = 0, out_pitch = 0, out_at = 0;
    int factor = 1, out_slots = 1;
    // The next of the video's frames; those handed over that it has not taken.
    int64_t next = GAP;
    int untaken = 0;
    std::set<int64_t> asked, drawn;

    Host(const std::string& key, int w, int h) : key(key), w(w), h(h) {}
    ~Host() {
        if (pid > 0) {
            kill(pid, SIGKILL);
            waitpid(pid, nullptr, 0);
        }
        if (map) munmap(map, size);
        if (talk >= 0) close(talk);
        if (memory >= 0) close(memory);
    }

    void send(const void* data, size_t n) {
        ssize_t r;
        do r = ::send(talk, data, n, MSG_NOSIGNAL);
        while (r < 0 && errno == EINTR);
        // (Why it is gone, it may have said.)
        if (r < 0)
            for (const auto until = Clock::now() + std::chrono::seconds(1);;) hear(until);
    }
    void tell(char kind, std::vector<int64_t> numbers) {
        std::string m(1, kind);
        m.append((const char*)numbers.data(), numbers.size() * 8);
        send(m.data(), m.size());
    }

    // One message, taken in; its kind.
    char hear(Clock::time_point until) {
        char m[4096];
        ssize_t n;
        for (;;) {
            const auto left =
                std::chrono::duration_cast<std::chrono::milliseconds>(until - Clock::now()).count();
            pollfd p{talk, POLLIN, 0};
            const int r = left > 0 ? poll(&p, 1, (int)left) : 0;
            if (r < 0 && errno == EINTR) continue;
            if (r <= 0) throw Trouble{"it takes too long"};
            n = recv(talk, m, sizeof m, MSG_DONTWAIT);
            if (n < 0 && (errno == EINTR || errno == EAGAIN)) continue;
            break;
        }
        if (n <= 0) {
            int status = 0;
            std::string how = "it ended by itself";
            if (waitpid(pid, &status, 0) == pid) {
                pid = -1;
                if (WIFSIGNALED(status))
                    how = std::string("it crashed (") + strsignal(WTERMSIG(status)) + ")";
            }
            throw Trouble{how};
        }
        int64_t v[4] = {};
        memcpy(v, m + 1, std::min<size_t>((size_t)n - 1, sizeof v));
        switch (m[0]) {
            case 'E': throw Trouble{readable(std::string(m + 1, (size_t)n - 1))};
            case 'R': ow = v[0], oh = v[1], num = v[2], den = v[3]; break;
            case 'I': untaken = std::max(untaken - 1, 0); break;
            case 'D':
                if (asked.erase(v[0])) drawn.insert(v[0]);
                break;
            case 'B': break;
            default: throw Trouble{"it says what makes no sense"};
        }
        return m[0];
    }

    void start(const What& what) {
        int pair[2];
        if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair))
            throw Trouble{strerror(errno)};
        talk = pair[0];
        memory = (int)syscall(SYS_memfd_create, "viddy-vapoursynth",
                              MFD_CLOEXEC | MFD_ALLOW_SEALING);
        std::string why = strerror(errno);
        if (memory >= 0)
            pid = sandbox::start({what.python, HOST, what.folder, what.home, pair[1], memory}, why);
        close(pair[1]);
        if (pid < 0) throw Trouble{why};
        const std::vector<sock_filter> shut = sandbox::no_programs();
        std::string m = "F";
        m.append((const char*)shut.data(), shut.size() * sizeof shut[0]);
        send(m.data(), m.size());
        m = "S";
        for (const std::string& f : {what.script, what.folder, std::to_string(w),
                                     std::to_string(h), what.num})
            m += f + '\0';
        m += what.den;
        send(m.data(), m.size());
        const auto until = Clock::now() + TO_LOAD;
        while (hear(until) != 'R') {
        }
        if (ow < 1 || oh < 1 || ow > LARGEST || oh > LARGEST)
            throw Trouble{"its pictures are too large"};
    }

    // The shared memory, for so many pictures at once.
    void lay_out(int n, int delay) {
        factor = n;
        out_slots = (delay - AHEAD + 2) * n;
        in_pitch = ((size_t)w + 63) / 64 * 64;
        out_pitch = ((size_t)ow + 63) / 64 * 64;
        out_at = in_pitch * (size_t)h * 3 * IN_SLOTS;
        size = out_at + out_pitch * (size_t)oh * 3 * (size_t)out_slots;
        if (ftruncate(memory, (off_t)size) ||
            fcntl(memory, F_ADD_SEALS, F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_SEAL))
            throw Trouble{strerror(errno)};
        void* p = mmap(nullptr, size, PROT_READ | PROT_WRITE, MAP_SHARED, memory, 0);
        if (p == MAP_FAILED) throw Trouble{strerror(errno)};
        map = (uint8_t*)p;
        tell('M', {(int64_t)size, (int64_t)in_pitch, IN_SLOTS, (int64_t)out_pitch, (int64_t)out_at,
                   out_slots, delay + BACK});
    }

    // Other frames come now, as after a seek.
    void begin_anew() {
        next += GAP;
        asked.clear();
        drawn.clear();
        tell('B', {next, next * factor});
        const auto until = Clock::now() + TO_DRAW;
        while (hear(until) != 'B') {
        }
        asked.clear();
        drawn.clear();
    }

    void take(const uint32_t* in, int stride) {
        const auto until = Clock::now() + TO_DRAW;
        while (untaken >= IN_SLOTS) hear(until);
        uint8_t* p[3];
        for (int i = 0; i < 3; i++)
            p[i] = map + in_pitch * (size_t)h * (size_t)(3 * (next % IN_SLOTS) + i);
        for (int y = 0; y < h; y++) {
            const uint8_t* s = (const uint8_t*)(in + (size_t)y * stride);
            uint8_t *r = p[0] + y * in_pitch, *g = p[1] + y * in_pitch, *b = p[2] + y * in_pitch;
            for (int x = 0; x < w; x++) r[x] = s[4 * x], g[x] = s[4 * x + 1], b[x] = s[4 * x + 2];
        }
        untaken++;
        tell('I', {next++});
    }

    void ask(int64_t k) {
        asked.insert(k);
        tell('O', {k});
    }

    void show(int64_t k, uint32_t* out, int stride) {
        const auto until = Clock::now() + TO_DRAW;
        while (!drawn.count(k)) hear(until);
        drawn.erase(k);
        const uint8_t* p[3];
        for (int i = 0; i < 3; i++)
            p[i] = map + out_at + out_pitch * (size_t)oh * (size_t)(3 * (k % out_slots) + i);
        for (int y = 0; y < oh; y++) {
            uint8_t* d = (uint8_t*)(out + (size_t)y * stride);
            const uint8_t *r = p[0] + y * out_pitch, *g = p[1] + y * out_pitch,
                          *b = p[2] + y * out_pitch;
            for (int x = 0; x < ow; x++)
                d[4 * x] = r[x], d[4 * x + 1] = g[x], d[4 * x + 2] = b[x], d[4 * x + 3] = 255;
        }
    }
};

// Starts and ends them, on a thread of its own that lasts as long as Viddy: they
// are killed when the thread that started them ends. It also keeps the last one
// used for a moment.
class Keeper {
    std::mutex lock;
    std::condition_variable news;
    std::deque<std::function<void()>> tasks;
    std::unique_ptr<Host> kept;
    Clock::time_point until;

    void work() {
        std::unique_lock<std::mutex> l(lock);
        for (;;) {
            if (!tasks.empty()) {
                auto t = std::move(tasks.front());
                tasks.pop_front();
                l.unlock();
                t();
                l.lock();
            } else if (kept && Clock::now() >= until) {
                std::unique_ptr<Host> old = std::move(kept);
                l.unlock();
                old.reset();
                l.lock();
            } else if (kept) {
                news.wait_until(l, until);
            } else {
                news.wait(l);
            }
        }
    }

public:
    static Keeper& get() {
        // (Never ended: its thread may outlive what comes after main.)
        static Keeper* k = [] {
            auto* k = new Keeper;
            std::thread([k] { k->work(); }).detach();
            return k;
        }();
        return *k;
    }

    // The one kept, if it runs this; else a new one.
    std::unique_ptr<Host> host(const std::string& hex, int w, int h) {
        const std::string key = hex + "|" + std::to_string(w) + "|" + std::to_string(h);
        std::unique_ptr<Host> old;
        {
            std::lock_guard<std::mutex> l(lock);
            old = std::move(kept);
        }
        if (old && old->key == key) {
            try {
                if (old->map) old->begin_anew();
                return old;
            } catch (const Trouble&) {
                // (It ended meanwhile.)
            }
        }
        old.reset();
        const What what(hex);
        if (!what.valid) throw Trouble{"it is not said which"};
        auto made = std::make_unique<Host>(key, w, h);
        std::string why;
        std::mutex m;
        std::condition_variable c;
        bool done = false, bad = false;
        {
            std::lock_guard<std::mutex> l(lock);
            tasks.push_back([&] {
                try {
                    made->start(what);
                } catch (const Trouble& t) {
                    why = t.why;
                    bad = true;
                }
                std::lock_guard<std::mutex> l(m);
                done = true;
                c.notify_one();
            });
        }
        news.notify_one();
        std::unique_lock<std::mutex> l(m);
        c.wait(l, [&] { return done; });
        if (bad) throw Trouble{why};
        return made;
    }

    void keep(std::unique_ptr<Host> h) {
        {
            std::lock_guard<std::mutex> l(lock);
            std::swap(kept, h);
            until = Clock::now() + KEPT;
        }
        news.notify_one();
    }
};

// ---------------------------------------------------------------- the filter

struct Filter {
    // Of the picture it gets and gives, and what of it is used.
    const int w, h;
    std::string what;
    int iw = 0, ih = 0, ow = 0, oh = 0, factor = 1, delay = 12;
    bool strict = false;

    std::unique_ptr<Host> host;
    bool begun = false, failed = false;
    int64_t first = 0, newest = -1;
    int k = 0;
    std::vector<uint32_t> last;
    // What each picture taken is to become.
    std::deque<int64_t> slots;

    Filter(int w, int h) : w(w), h(h) {}
    ~Filter() {
        if (host && !failed) Keeper::get().keep(std::move(host));
    }

    void begin() {
        begun = true;
        if (iw < 1 || ih < 1 || ow < 1 || oh < 1 || std::max(iw, ow) > w || std::max(ih, oh) > h)
            throw Trouble{"its pictures have another size"};
        host = Keeper::get().host(what, iw, ih);
        if (host->ow != ow || host->oh != oh) throw Trouble{"its pictures have another size"};
        if (!host->map) host->lay_out(factor, delay);
        if (host->factor != factor) throw Trouble{"its frame rate is another"};
        first = host->next;
    }

    void update(const uint32_t* in, uint32_t* out) {
        if (!begun) begin();
        if (factor > 1 && newest >= 0 && k < factor - 1 && same(in)) {
            k++;
        } else {
            k = 0;
            if (factor > 1) remember(in);
            newest = host->next;
            host->take(in, w);
            // All that can be drawn now that it is there.
            if (newest - AHEAD >= first)
                for (int i = 0; i < factor; i++) host->ask((newest - AHEAD) * factor + i);
        }
        slots.push_back(newest * factor + k);
        if ((int64_t)slots.size() <= (int64_t)delay * factor) {
            // (Dropped by the caller.)
            memset(out, 0, (size_t)w * h * 4);
            return;
        }
        const int64_t at = slots.front();
        slots.pop_front();
        host->show(at, out, w);
    }

    bool same(const uint32_t* in) const {
        for (int y = 0; y < ih; y++)
            if (memcmp(in + (size_t)y * w, last.data() + (size_t)y * iw, (size_t)iw * 4))
                return false;
        return true;
    }
    void remember(const uint32_t* in) {
        last.resize((size_t)iw * ih);
        for (int y = 0; y < ih; y++)
            memcpy(last.data() + (size_t)y * iw, in + (size_t)y * w, (size_t)iw * 4);
    }

    // Without the script: the video, as large as its pictures would be.
    void plain(const uint32_t* in, uint32_t* out) const {
        if (iw < 1 || ih < 1 || ow < 1 || oh < 1 || std::max(iw, ow) > w ||
            std::max(ih, oh) > h) {
            memcpy(out, in, (size_t)w * h * 4);
            return;
        }
        for (int y = 0; y < oh; y++)
            for (int x = 0; x < ow; x++)
                out[(size_t)y * w + x] =
                    in[(size_t)((int64_t)y * ih / oh) * w + (size_t)((int64_t)x * iw / ow)];
    }
};

}  // namespace

// For the app: runs the script for a video of this size, to see whether it works
// and what it makes ("width height rate/rate"); else false, and why. It is kept
// for a moment, for the filter to go on with.
API int viddy_vapoursynth_try(const char* what, int w, int h, char* out, int n) {
    try {
        auto host = Keeper::get().host(what, w, h);
        snprintf(out, (size_t)n, "%lld %lld %lld %lld", (long long)host->ow, (long long)host->oh,
                 (long long)host->num, (long long)host->den);
        Keeper::get().keep(std::move(host));
        return 1;
    } catch (const Trouble& t) {
        snprintf(out, (size_t)n, "%s", t.why.c_str());
        return 0;
    }
}

// What went wrong since the last call, if anything did.
API int viddy_vapoursynth_trouble(char* out, int n) {
    std::lock_guard<std::mutex> l(trouble_lock);
    if (trouble.empty()) return 0;
    snprintf(out, (size_t)n, "%s", trouble.c_str());
    trouble.clear();
    return 1;
}

API int f0r_init() { return 1; }
API void f0r_deinit() {}
API void f0r_get_plugin_info(f0r_plugin_info_t* i) {
    i->name = "viddy_vapoursynth";
    i->author = "Lunar Magma";
    i->plugin_type = 0;  // filter
    i->color_model = 1;  // RGBA8888
    i->frei0r_version = 1;
    i->major_version = 1;
    i->minor_version = 0;
    i->num_params = 8;
    i->explanation = "A VapourSynth script, shut in";
}
API void f0r_get_param_info(f0r_param_info_t* i, int index) {
    static const char* const NAMES[] = {"what",       "width",  "height", "width out",
                                        "height out", "factor", "delay",  "strict"};
    i->name = NAMES[std::clamp(index, 0, 7)];
    i->type = index == 0 ? 4 : 1;  // string, double
    i->explanation = "";
}
API f0r_instance_t f0r_construct(unsigned int w, unsigned int h) {
    return new Filter((int)w, (int)h);
}
API void f0r_destruct(f0r_instance_t p) { delete (Filter*)p; }
API void f0r_set_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    auto* s = (Filter*)p;
    // (Not once it runs.)
    if (s->begun) return;
    if (index == 0) {
        s->what = *(char**)v;
        return;
    }
    const int d = (int)std::clamp(*(double*)v + 0.5, 0.0, 1e6);
    switch (index) {
        case 1: s->iw = d; break;
        case 2: s->ih = d; break;
        case 3: s->ow = d; break;
        case 4: s->oh = d; break;
        case 5: s->factor = std::clamp(d, 1, MOST_FACTOR); break;
        case 6: s->delay = std::clamp(d, AHEAD, 64); break;
        case 7: s->strict = d > 0; break;
    }
}
API void f0r_get_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    auto* s = (Filter*)p;
    if (index == 0) {
        *(const char**)v = s->what.c_str();
        return;
    }
    const int values[] = {0, s->iw, s->ih, s->ow, s->oh, s->factor, s->delay, s->strict};
    *(double*)v = values[std::clamp(index, 0, 7)];
}
API void f0r_update(f0r_instance_t p, double, const uint32_t* in, uint32_t* out) {
    auto* s = (Filter*)p;
    // (None chosen: nothing is done, as when it is tried whether FFmpeg has frei0r.)
    if (!s->what.empty() && !s->failed) {
        try {
            s->update(in, out);
            return;
        } catch (const Trouble& t) {
            s->failed = true;
            s->host.reset();
            if (s->strict) {
                // (A filter can't tell FFmpeg that it failed, and an export
                // without the script is not what was asked for.)
                fprintf(stderr, "\nERROR: the VapourSynth script stopped: %s\n", t.why.c_str());
                fflush(stderr);
                _exit(1);
            }
            std::lock_guard<std::mutex> l(trouble_lock);
            trouble = t.why;
        }
    }
    s->plain(in, out);
}
