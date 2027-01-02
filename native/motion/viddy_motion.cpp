// Motion interpolation with MVTools, on the processor, as a frei0r filter:
// FFmpeg runs it for playback (through mpv's lavfi bridge) and for export.
//
// As with RIFE's filter, the frame rate is multiplied before this one
// (fps=N*source), which repeats every frame N times, and it replaces the
// repeats: with P the frame before and C the current one, repeat k of C becomes
// the picture (k+1)/N of the way from P to C, and the last one is C itself. That
// is N-1 output frames late. It also gives everything "delay" frames later, to
// have several under way on all of the processor's cores, and to know the frame
// after C, from which MVTools fills what a moving thing uncovers. The caller
// takes both back with setpts, and drops the first "delay" frames.
//
// Parameters: "multiplier" (N) and "delay" (at least N).
//
// MVTools finds the motion, by the brightness, and where another scene begins;
// mover.cpp makes the pictures, or gpu.cpp the same ones on the graphics chip.

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include <algorithm>
#include <condition_variable>
#include <deque>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <thread>
#include <vector>

#include "Fakery.h"
#include "MVAnalysisData.h"
#include "MaskFun.h"
#include "gpu.h"
#include "host.h"
#include "mover.h"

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

// More threads than this gain nothing with so few frames under way.
const int MOST_WORKERS = 12;

// The motion is looked for in the picture at half the size, as that is a quarter
// of the work and comes as close to the real frames, or closer: there, blocks of
// 8 pixels (16 of the picture) that overlap by half, followed to half a pixel (a
// whole one of the picture).
const int SMALLER = 2;
const int BLOCK = 8;
const int PEL = 2;
// From MVTools' numbers to half pixels of the picture.
const int UNIT = 2 * SMALLER / PEL;
// How much blocks are held to what those around them do: half more than
// MVTools' own choice, as so small ones are easily led astray.
const int COHERENCE = 1500 * BLOCK * BLOCK / 64;
// How much faster than MVTools' default things must part for what is between
// them to count as hidden.
const double PARTING = 200;
// Pictures that differ by less, for each pixel, are the same one again.
const float STILL = 0.3f;

std::mutex users_lock;
int users = 0;

struct Interpolator {
    const int w, h;
    int n = 2, delay = 6;

    VSCore core;
    // The pictures; how bright they are, at half the size; that in all the sizes the motion is
    // looked for in; the motion from each to the next, and to the one before; and
    // the pictures made.
    VSNode *source = nullptr, *light = nullptr, *sizes = nullptr, *back = nullptr,
           *forth = nullptr, *flow = nullptr;
    MVAnalysisData blocks{};
    bool failed = false;

    // The frames so far, without repeats; and what came last.
    int frames = 0;
    int k = 0;

    // What each picture taken is to become: frame `at` of the interpolated ones.
    std::deque<int64_t> slots;

    struct Task {
        VSNode* node;
        int n;
        // The oldest frame of the video it needs.
        int from;
    };
    std::mutex lock;
    std::condition_variable news;
    std::deque<Task> waiting;
    std::multiset<int> needed;
    bool over = false;
    std::vector<std::thread> workers;
    std::unique_ptr<Gpu> gpu;

    Interpolator(int w, int h) : w(w), h(h) {}
    ~Interpolator() {
        {
            std::lock_guard<std::mutex> l(lock);
            over = true;
        }
        news.notify_all();
        for (auto& t : workers) t.join();
        for (VSNode* v : {flow, forth, back, sizes, light, source})
            if (v) host::api()->freeNode(v);
    }

    void work() {
        std::unique_lock<std::mutex> l(lock);
        for (;;) {
            news.wait(l, [&] { return over || !waiting.empty(); });
            if (over) return;
            Task t = waiting.front();
            waiting.pop_front();
            l.unlock();
            host::api()->freeFrame(host::get(t.node, t.n));
            l.lock();
            needed.erase(needed.find(t.from));
        }
    }
    void later(VSNode* node, int64_t at, int from) {
        {
            std::lock_guard<std::mutex> l(lock);
            waiting.push_back({node, (int)at, std::max(from, 0)});
            needed.insert(std::max(from, 0));
        }
        news.notify_one();
    }

    // MVTools' filters. They want to see the first two frames.
    void set_up() {
        const VSAPI* vs = host::api();
        auto args = [&](std::initializer_list<std::pair<const char*, VSNode*>> clips,
                        std::initializer_list<std::pair<const char*, int>> numbers) {
            VSMap* m = vs->createMap();
            for (auto& c : clips) vs->mapSetNode(m, c.first, c.second, maReplace);
            for (auto& i : numbers) vs->mapSetInt(m, i.first, i.second, maReplace);
            return m;
        };
        std::string why;
        sizes = host::call(
            &core, "Super",
            args({{"clip", light}},
                 {{"hpad", BLOCK}, {"vpad", BLOCK}, {"pel", PEL}, {"sharp", 0}}),
            why);
        auto analyse = [&](int backwards) {
            return host::call(&core, "Analyse",
                              args({{"super", sizes}},
                                   {{"isb", backwards},
                                    {"blksize", BLOCK},
                                    {"overlap", BLOCK / 2},
                                    {"chroma", 0},
                                    {"lambda", COHERENCE},
                                    {"truemotion", 1}}),
                              why);
        };
        if (sizes) back = analyse(1);
        if (back) forth = analyse(0);
        if (forth) {
            char error[512] = "";
            adataFromVectorClip(&blocks, back, "viddy_motion", "back", vs, error, sizeof error);
            if (*error)
                why = error;
            else
                flow = host::filter(&core, 4 * w, h, make, this);
        }
        if (!flow) {
            fprintf(stderr, "viddy_motion: %dx%d: %s\n", w, h, why.c_str());
            failed = true;
            return;
        }
        flow->rate = n;
        gpu.reset(new Gpu(w, h, blocks.nBlkX * blocks.nBlkY));
        int count = std::clamp((int)std::thread::hardware_concurrency(), 2, MOST_WORKERS);
        for (int i = 0; i < count; i++) workers.emplace_back([this] { work(); });
    }

    // What MVTools found out about a picture's blocks.
    struct Found {
        FakeGroupOfPlanes all;
        // (Not beyond the first picture.)
        bool valid;
        // How much the pictures still differ once moved, for each pixel; and how
        // much of them by more than 6, and by more than 12.
        float differ = 0, some = 0, much = 0;

        Found(const Interpolator& i, VSNode* node, int n, VSFrameContext* c) {
            const VSAPI* vs = host::api();
            const VSFrame* f = vs->getFrameFilter(n, node, c);
            fgopInit(&all, &i.blocks);
            const char* data =
                f ? vs->mapGetData(vs->getFramePropertiesRO(f), prop_MVTools_vectors, 0, nullptr)
                  : nullptr;
            if (data) fgopUpdate(&all, (const uint8_t*)data);
            valid = data && fgopIsValid(&all);
            vs->freeFrame(f);
            if (!valid) return;
            const int count = i.blocks.nBlkX * i.blocks.nBlkY, pixels = BLOCK * BLOCK;
            int64_t sum = 0;
            int over_6 = 0, over_12 = 0;
            for (int b = 0; b < count; b++) {
                const int64_t sad = fgopGetBlock(&all, 0, b)->vector.sad;
                sum += sad;
                over_6 += sad > 6 * pixels;
                over_12 += sad > 12 * pixels;
            }
            differ = (float)sum / (float)((int64_t)count * pixels);
            some = (float)over_6 / count;
            much = (float)over_12 / count;
        }
        ~Found() { fgopDeinit(&all); }

        // Far more than `usual` is left over: nothing was followed there.
        bool jumps(float usual) const { return differ > 3 * usual + 2; }

        void motion(Between::Motion& m, int across, int down) const {
            m.x.resize((size_t)across * down);
            m.y.resize((size_t)across * down);
            MakeVectorSmallMasks(&all, across, down, m.x.data(), across, m.y.data(), across);
            m.settle(across, down, UNIT);
        }
    };

    // Does another scene begin between two pictures? Then more is left over than
    // between those before and after them, be the scene dark or full of motion.
    static bool cut(const Found& to_left, const Found& to_right, const Found& before,
                    const Found& after) {
        if (!to_left.valid || !to_right.valid) return true;
        if (std::max(to_left.much, to_right.much) > 0.5f) return true;
        // Where nothing happens before and after, that says nothing: so it is at
        // each step of a cartoon that shows its drawings twice.
        float usual = 0;
        for (const Found* f : {&before, &after})
            if (f->valid) usual = std::max(usual, f->differ);
        if (usual < STILL) return std::max(to_left.some, to_right.some) > 0.4f;
        return to_left.jumps(usual) && to_right.jumps(usual);
    }

    static const VSFrame* VS_CC make(int n, int why, void* data, void**, VSFrameContext* c,
                                     VSCore*, const VSAPI* vs) {
        return ((const Interpolator*)data)->make(n, why, c, vs);
    }
    const VSFrame* make(int at, int why, VSFrameContext* c, const VSAPI* vs) const {
        const int l = at / n, r = l + 1;
        if (why == arInitial) {
            for (int i : {l, r})
                for (VSNode* v : {source, light, back, forth}) vs->requestFrameFilter(i, v, c);
            return nullptr;
        }
        const VSFrame* left = vs->getFrameFilter(l, source, c);
        const Found to_left(*this, forth, r, c), to_right(*this, back, l, c);
        const Found before(*this, forth, l, c), after(*this, back, r, c);
        // (Another scene: the picture just changes.)
        if (!left || cut(to_left, to_right, before, after)) return left;
        const VSFrame* right = vs->getFrameFilter(r, source, c);

        Between b;
        b.left = (const uint32_t*)vs->getReadPtr(left, 0);
        b.right = (const uint32_t*)vs->getReadPtr(right, 0);
        b.w = w;
        b.h = h;
        b.time = (at % n * 256 + n / 2) / n;
        b.across = blocks.nBlkX;
        b.down = blocks.nBlkY;
        to_left.motion(b.to_left, b.across, b.down);
        to_right.motion(b.to_right, b.across, b.down);
        const float usual = std::min(to_left.differ, to_right.differ);
        const auto usable = [&](const Found& f) {
            return f.valid && f.much <= 0.5f && !f.jumps(usual);
        };
        if (usable(before) && usable(after)) {
            before.motion(b.before, b.across, b.down);
            after.motion(b.after, b.across, b.down);
        } else {
            b.before = b.to_left;
            b.after = b.to_right;
        }
        const VSFrame *dim = vs->getFrameFilter(l, light, c), *dim_right = vs->getFrameFilter(r, light, c);
        b.stay(vs->getReadPtr(dim, 0), vs->getReadPtr(dim_right, 0), w / SMALLER, h / SMALLER);
        vs->freeFrame(dim);
        vs->freeFrame(dim_right);
        auto hidden = [&](const Found& f, bool backwards, int time) {
            std::vector<uint8_t> m((size_t)b.across * b.down);
            MakeVectorOcclusionMaskTime(&f.all, backwards, b.across, b.down, PARTING, 1, PEL,
                                        m.data(), b.across, time, BLOCK / 2, BLOCK / 2);
            return m;
        };
        b.hidden_left = hidden(to_left, false, b.time);
        b.hidden_right = hidden(to_right, true, 256 - b.time);

        VSFrame* made = host::new_frame(4 * w, h);
        uint32_t* out = (uint32_t*)vs->getWritePtr(made, 0);
        if (!gpu->draw(b, l, r, out)) b.draw(out);
        vs->freeFrame(left);
        vs->freeFrame(right);
        return made;
    }

    // Another frame of the video.
    void take(const uint32_t* in) {
        if (!source) {
            source = host::source(&core, 4 * w, h);
            light = host::source(&core, w / SMALLER, h / SMALLER);
        }
        const VSAPI* vs = host::api();
        VSFrame* f = host::new_frame(4 * w, h);
        memcpy(vs->getWritePtr(f, 0), in, (size_t)w * h * 4);
        VSFrame* g = host::new_frame(w / SMALLER, h / SMALLER);
        dim(in, w, h, vs->getWritePtr(g, 0));
        const int c = frames++;
        host::put(source, c, f);
        host::put(light, c, g);
        if (c < 1) return;
        if (!flow && !failed) set_up();
        if (failed) return;
        // All that can be begun with it, in the order it is needed.
        later(sizes, c, c);
        later(forth, c, c - 1);
        later(back, c - 1, c - 1);
        // (From frame c-2 to c-1, with the one before and after.)
        if (c >= 2)
            for (int i = 1; i < n; i++) later(flow, (int64_t)(c - 2) * n + i, c - 3);
    }

    void show(int64_t at, uint32_t* o) {
        // (The frames themselves are there as they came.)
        const VSFrame* f = at % n && !failed ? host::get(flow, (int)at) : nullptr;
        if (!f) f = host::get(source, (int)(at / n));
        const VSAPI* vs = host::api();
        if (f)
            memcpy(o, vs->getReadPtr(f, 0), (size_t)w * h * 4);
        else
            memset(o, 0, (size_t)w * h * 4);
        vs->freeFrame(f);
    }

    // Is this the last frame once more?
    bool repeated(const uint32_t* in) const {
        const VSFrame* last = host::get(source, frames - 1);
        const bool same = !memcmp(in, host::api()->getReadPtr(last, 0), (size_t)w * h * 4);
        host::api()->freeFrame(last);
        return same;
    }

    void update(const uint32_t* in, uint32_t* o) {
        const size_t bytes = (size_t)w * h * 4;
        if (n < 2) {
            memcpy(o, in, bytes);
            return;
        }
        if (frames && k < n - 1 && repeated(in)) {
            k++;
        } else {
            k = 0;
            take(in);
        }
        // (Before the first frame there is nothing.)
        const int64_t c = frames - 1;
        slots.push_back(c ? (c - 1) * n + k + 1 : 0);
        if ((int64_t)slots.size() <= std::max(delay, n)) {
            // (Dropped by the caller.)
            memset(o, 0, bytes);
            return;
        }
        const int64_t at = slots.front();
        slots.pop_front();
        show(at, o);
        // What is neither to be shown any more nor needed for what is.
        int before = (int)(at / n) - 1;
        {
            std::lock_guard<std::mutex> l(lock);
            if (!needed.empty()) before = std::min(before, *needed.begin());
        }
        host::forget(&core, before);
    }
};

}  // namespace

// For the app: the graphics chip that draws the pictures now, or null.
API const char* viddy_motion_gpu() { return Gpu::name(); }

API int f0r_init() { return 1; }
API void f0r_deinit() {}
API void f0r_get_plugin_info(f0r_plugin_info_t* i) {
    i->name = "viddy_motion";
    i->author = "Lunar Magma";
    i->plugin_type = 0;  // filter
    i->color_model = 1;  // RGBA8888
    i->frei0r_version = 1;
    i->major_version = 1;
    i->minor_version = 0;
    i->num_params = 2;
    i->explanation = "MVTools' motion interpolation of repeated frames";
}
API void f0r_get_param_info(f0r_param_info_t* i, int index) {
    i->name = index == 0 ? "multiplier" : "delay";
    i->type = 1;  // double
    i->explanation = index == 0 ? "How often each frame is repeated"
                                : "How many frames later each is given";
}
API f0r_instance_t f0r_construct(unsigned int w, unsigned int h) {
    std::lock_guard<std::mutex> l(users_lock);
    users++;
    return new Interpolator((int)w, (int)h);
}
API void f0r_destruct(f0r_instance_t p) {
    delete (Interpolator*)p;
    std::lock_guard<std::mutex> l(users_lock);
    if (--users == 0) host::tidy();
}
API void f0r_set_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    auto* s = (Interpolator*)p;
    // (Not once it runs.)
    if (s->frames) return;
    int d = (int)(*(double*)v + 0.5);
    if (index == 0) s->n = std::clamp(d, 1, 8);
    if (index == 1) s->delay = std::clamp(d, 1, 64);
}
API void f0r_get_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    auto* s = (Interpolator*)p;
    *(double*)v = index == 0 ? s->n : s->delay;
}
API void f0r_update(f0r_instance_t p, double, const uint32_t* in, uint32_t* out) {
    ((Interpolator*)p)->update(in, out);
}
