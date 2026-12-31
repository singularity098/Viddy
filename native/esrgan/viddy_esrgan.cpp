// Upscaling with the compact Real-ESRGAN networks as a frei0r filter, so FFmpeg
// runs it both for playback (through mpv's lavfi bridge) and for export.
//
// A frei0r filter gives a picture of the size it takes. So it is handed one of
// twice the size with the small picture in its upper left corner (pad=...), and
// draws the large one over all of it.
//
// To keep the GPU busy, several pictures are under way at once, and each comes
// out DELAY pictures later: the caller gives the pictures their times back, drops
// the first DELAY that come out (nothing yet), and repeats the last one that
// often (see upscale_filters in enhance.rs).
//
// Only what changed since the picture before is drawn again: drawn video often
// holds a picture for two or three frames, or moves only a mouth.
//
// Parameter: "drawn" (the network for drawn video, not the one for film).
//
// The networks are in ../models/esrgan, seen from this library's folder; made
// by convert.py, they draw twice the size.

#include <dlfcn.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <deque>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "command.h"
#include "gpu.h"
#include "net.h"
#include "pipeline.h"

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

// How much larger the networks draw.
const int LARGER = 2;
// The edge is repeated this far around the picture: the networks take what is
// outside for black, which would show in the outermost pixels.
const int AROUND = 8;
// How many pictures later one comes out (as in enhance.rs), and how many are
// drawn at once: while one is on its way to or from the GPU it draws the other.
const int DELAY = 3;
const int WORKERS = 2;
// Two pictures are compared in squares of this size. A square is the same if no
// colour is further off than this: less is only the compression's doing.
const int SQUARE = 32;
const int SAME = 2;
// A changed pixel shows in what is drawn around it: that far is drawn anew, and
// that much more is looked at for it.
const int SPREAD = 16, CONTEXT = 32;

// RGBA as whole numbers to what the network takes, on the GPU.
const char BEFORE[] = R"(#version 450
layout (constant_id = 0) const int around = 0;
layout (binding = 0) readonly buffer from { uint from_data[]; };
layout (binding = 1) writeonly buffer to { sfp to_data[]; };
layout (push_constant) uniform parameter { int w; int h; int outw; int outh; int outcstep; } p;
void main()
{
    ivec3 g = ivec3(gl_GlobalInvocationID);
    if (g.x >= p.outw || g.y >= p.outh || g.z >= 3)
        return;
    ivec2 at = clamp(g.xy - around, ivec2(0), ivec2(p.w - 1, p.h - 1));
    uint c = (from_data[at.y * p.w + at.x] >> (8 * g.z)) & 255u;
    buffer_st1(to_data, g.z * p.outcstep + g.y * p.outw + g.x, afp(float(c) / 255.0));
}
)";
// And back: the networks draw the difference to the repeated pixels.
const char AFTER[] = R"(#version 450
layout (constant_id = 0) const int around = 0;
layout (constant_id = 1) const int larger = 1;
layout (binding = 0) readonly buffer from { uint from_data[]; };
layout (binding = 1) readonly buffer drawn { sfp drawn_data[]; };
layout (binding = 2) writeonly buffer to { uint to_data[]; };
layout (push_constant) uniform parameter { int w; int h; int drawnw; int drawncstep; } p;
void main()
{
    ivec2 g = ivec2(gl_GlobalInvocationID.xy);
    if (g.x >= p.w * larger || g.y >= p.h * larger)
        return;
    uint was = from_data[(g.y / larger) * p.w + g.x / larger];
    ivec2 at = g + around * larger;
    uint c = 255u << 24;
    for (int i = 0; i < 3; i++)
    {
        float v = float(buffer_ld1(drawn_data, i * p.drawncstep + at.y * p.drawnw + at.x));
        v = float((was >> (8 * i)) & 255u) + v * 255.0 + 0.5;
        c |= uint(clamp(v, 0.0, 255.0)) << (8 * i);
    }
    to_data[g.y * p.w * larger + g.x] = c;
}
)";

std::string model_dir() {
    Dl_info info;
    if (!dladdr((void*)&model_dir, &info) || !info.dli_fname) return "";
    std::string p = info.dli_fname;
    size_t slash = p.rfind('/');
    p = slash == std::string::npos ? "." : p.substr(0, slash);
    return p + "/../models/esrgan/";
}

// A GPU, or none. It is kept until the process ends, as the networks are:
// every seek makes the filter anew, which should not take a second each time.
ncnn::VulkanDevice* gpu() {
    static ncnn::VulkanDevice* device = [] {
        ncnn::create_gpu_instance();
        return ncnn::get_gpu_count() < 1 ? nullptr
                                         : ncnn::get_gpu_device(ncnn::get_default_gpu_index());
    }();
    return device;
}

struct Network {
    ncnn::Net net;
    std::unique_ptr<ncnn::Pipeline> before, after;
    bool works = false;

    explicit Network(bool drawn) {
        ncnn::VulkanDevice* device = gpu();
        if (!device) return;
        net.opt.use_vulkan_compute = true;
        // (Where the GPU has them.)
        net.opt.use_fp16_packed = true;
        net.opt.use_fp16_storage = true;
        net.opt.use_fp16_arithmetic = true;
        net.set_vulkan_device(device);
        std::string m = model_dir() + (drawn ? "drawn" : "film");
        if (net.load_param((m + ".param").c_str()) != 0 ||
            net.load_model((m + ".bin").c_str()) != 0)
            return;
        std::vector<ncnn::vk_specialization_type> constants(2);
        constants[0].i = AROUND;
        constants[1].i = LARGER;
        after = shader(device, AFTER, sizeof AFTER - 1, constants, 1);
        constants.resize(1);
        before = shader(device, BEFORE, sizeof BEFORE - 1, constants, 3);
        works = before && after;
    }

    std::unique_ptr<ncnn::Pipeline> shader(ncnn::VulkanDevice* device, const char* code, int size,
                                           const std::vector<ncnn::vk_specialization_type>& with,
                                           int channels) {
        std::vector<uint32_t> spirv;
        if (ncnn::compile_spirv_module(code, size, net.opt, spirv) != 0) return nullptr;
        auto p = std::make_unique<ncnn::Pipeline>(device);
        p->set_optimal_local_size_xyz(8, 8, channels);
        if (p->create(spirv.data(), spirv.size() * 4, with) != 0) return nullptr;
        return p;
    }
};

const Network& network(bool drawn) {
    static std::mutex lock;
    static Network* all[2] = {};
    std::lock_guard<std::mutex> l(lock);
    if (!all[drawn]) all[drawn] = new Network(drawn);
    return *all[drawn];
}

struct Area {
    int x0, y0, x1, y1;
    int w() const { return x1 - x0; }
    int h() const { return y1 - y0; }
    bool empty() const { return x1 <= x0 || y1 <= y0; }
    Area grown(int by, int w, int h) const {
        return {std::max(x0 - by, 0), std::max(y0 - by, 0), std::min(x1 + by, w),
                std::min(y1 + by, h)};
    }
};

// Draws with memory of its own, for one thread.
struct Artist {
    std::unique_ptr<ncnn::VkBlobAllocator> blobs;
    std::unique_ptr<ncnn::VkStagingAllocator> staging;

    // `part` of the picture `in` (`w` wide), twice as large, into `out`.
    bool draw(const Network& n, const uint32_t* in, int w, const Area& part, ncnn::Mat& out) {
        if (!n.works) return false;
        ncnn::VulkanDevice* device = gpu();
        if (!blobs) {
            blobs = std::make_unique<ncnn::VkBlobAllocator>(device);
            staging = std::make_unique<ncnn::VkStagingAllocator>(device);
        }
        ncnn::Option opt = n.net.opt;
        opt.blob_vkallocator = blobs.get();
        opt.workspace_vkallocator = blobs.get();
        opt.staging_vkallocator = staging.get();
        ncnn::Mat small(part.w(), part.h(), (size_t)4u, 1);
        if (small.empty()) return false;
        for (int y = 0; y < part.h(); y++)
            memcpy((uint32_t*)small.data + (size_t)y * part.w(),
                   in + (size_t)(part.y0 + y) * w + part.x0, (size_t)part.w() * 4);

        ncnn::VkCompute cmd(device);
        ncnn::VkMat from, a, b, large;
        cmd.record_clone(small, from, opt);
        size_t each = opt.use_fp16_storage ? 2u : 4u;
        a.create(part.w() + 2 * AROUND, part.h() + 2 * AROUND, 3, each, 1, blobs.get());
        large.create(part.w() * LARGER, part.h() * LARGER, (size_t)4u, 1, blobs.get());
        if (from.empty() || a.empty() || large.empty()) return false;
        std::vector<ncnn::vk_constant_type> c(5);
        c[0].i = part.w();
        c[1].i = part.h();
        c[2].i = a.w;
        c[3].i = a.h;
        c[4].i = (int)a.cstep;
        cmd.record_pipeline(n.before.get(), {from, a}, c, a);
        {
            ncnn::Extractor ex = n.net.create_extractor();
            ex.set_blob_vkallocator(blobs.get());
            ex.set_workspace_vkallocator(blobs.get());
            ex.set_staging_vkallocator(staging.get());
            if (ex.input("in0", a) != 0 || ex.extract("out0", b, cmd) != 0) return false;
        }
        if (b.elempack != 1) {
            ncnn::VkMat flat;
            device->convert_packing(b, flat, 1, cmd, opt);
            b = flat;
        }
        if (b.empty() || b.w != a.w * LARGER || b.h != a.h * LARGER || b.c != 3) return false;
        c.resize(4);
        c[2].i = b.w;
        c[3].i = (int)b.cstep;
        cmd.record_pipeline(n.after.get(), {from, b, large}, c, large);
        cmd.record_clone(large, out, opt);
        return cmd.submit_and_wait() == 0 && !out.empty();
    }
};

typedef std::vector<uint32_t> Pixels;

// Where the next filter made begins to draw, in seconds (`viddy_esrgan_from`):
// a player seeks by going through all pictures since the last whole one, and
// drops those before the place wanted only after they were filtered.
const double ALWAYS = -1e18; // (or less)
std::atomic<double> begins{ALWAYS};
// Should that place not come, it draws after so many seconds all the same.
const double PATIENCE = 5;
// So many pictures after that place, the seek is over.
const int SETTLED = 8;

double seconds() {
    return std::chrono::duration<double>(std::chrono::steady_clock::now().time_since_epoch())
        .count();
}

struct Job {
    std::shared_ptr<const Pixels> in;
    // What of it is to be drawn: the rest is as the job before made it.
    Area part;
    std::shared_ptr<Job> before;
    bool drawn = false;
    // Not to be drawn at all: it is not going to be shown.
    bool passed = false;
    // Under the filter's lock:
    std::shared_ptr<const Pixels> out;
};

struct Upscaler {
    // Of the large picture, and of the small one.
    const int w, h, sw, sh;
    bool drawn = false;

    std::mutex lock;
    std::condition_variable news;
    std::deque<std::shared_ptr<Job>> waiting;
    bool over = false;
    std::vector<std::thread> workers;

    // Those not given back yet, the oldest first.
    std::deque<std::shared_ptr<Job>> under_way;
    std::shared_ptr<Job> last;

    // (Left there until it plays on from it: for one seek several filters may be
    // made, the first of them for a picture or two.)
    const double sought = begins;
    double from = sought;
    int since = 0;
    const double made = seconds();
    double time_before = ALWAYS;

    Upscaler(int w, int h) : w(w), h(h), sw(w / LARGER), sh(h / LARGER) {}
    ~Upscaler() {
        {
            std::lock_guard<std::mutex> l(lock);
            over = true;
        }
        news.notify_all();
        for (auto& t : workers) t.join();
    }

    void work() {
        Artist artist;
        std::unique_lock<std::mutex> l(lock);
        for (;;) {
            news.wait(l, [&] { return over || !waiting.empty(); });
            if (over) return;
            auto job = waiting.front();
            waiting.pop_front();
            l.unlock();
            std::shared_ptr<Pixels> out = draw(artist, *job);
            l.lock();
            // (It was taken up earlier, by the other thread.)
            news.wait(l, [&] { return over || !job->before || job->before->out; });
            if (over) return;
            if (job->before) {
                auto old = job->before->out;
                l.unlock();
                put_together(*job, *old, *out);
                l.lock();
            }
            job->out = out;
            job->before = nullptr;
            job->in = nullptr;
            news.notify_all();
        }
    }

    // The part drawn, in a picture of the full size.
    std::shared_ptr<Pixels> draw(Artist& artist, const Job& job) {
        if (job.part.empty()) return nullptr;
        Area seen = job.before ? job.part.grown(CONTEXT, sw, sh) : job.part;
        ncnn::Mat m;
        bool ok = artist.draw(network(job.drawn), job.in->data(), sw, seen, m);
        auto out = std::make_shared<Pixels>((size_t)sw * LARGER * sh * LARGER);
        for (int y = job.part.y0 * LARGER; y < job.part.y1 * LARGER; y++) {
            uint32_t* to = out->data() + (size_t)y * sw * LARGER;
            if (ok) {
                const uint32_t* from = (const uint32_t*)m.data +
                                       (size_t)(y - seen.y0 * LARGER) * seen.w() * LARGER;
                memcpy(to + job.part.x0 * LARGER,
                       from + (job.part.x0 - seen.x0) * LARGER,
                       (size_t)job.part.w() * LARGER * 4);
            } else {
                // (The GPU has not the memory, say: only its pixels repeated.)
                const uint32_t* from = job.in->data() + (size_t)(y / LARGER) * sw;
                for (int x = job.part.x0 * LARGER; x < job.part.x1 * LARGER; x++)
                    to[x] = from[x / LARGER];
            }
        }
        return out;
    }

    // What was drawn, in the picture before.
    void put_together(const Job& job, const Pixels& old, Pixels& out) const {
        size_t row = (size_t)sw * LARGER;
        size_t x0 = (size_t)job.part.x0 * LARGER, x1 = (size_t)job.part.x1 * LARGER;
        for (int y = 0; y < sh * LARGER; y++) {
            const uint32_t* from = old.data() + y * row;
            uint32_t* to = out.data() + y * row;
            if (y < job.part.y0 * LARGER || y >= job.part.y1 * LARGER) {
                memcpy(to, from, row * 4);
            } else {
                memcpy(to, from, x0 * 4);
                memcpy(to + x1, from + x1, (row - x1) * 4);
            }
        }
    }

    // Where a picture (`in`, its rows `w` apart) is not what `was` drawn.
    Area changed(const uint32_t* in, const Pixels& was) const {
        Area a = {sw, sh, 0, 0};
        for (int y = 0; y < sh; y++) {
            const uint8_t* p = (const uint8_t*)(in + (size_t)y * w);
            const uint8_t* q = (const uint8_t*)(was.data() + (size_t)y * sw);
            for (int x = 0; x < sw; x += SQUARE) {
                int n = std::min(SQUARE, sw - x) * 4;
                uint8_t most = 0;
                for (int i = x * 4; i < x * 4 + n; i++) {
                    uint8_t d = p[i] > q[i] ? p[i] - q[i] : q[i] - p[i];
                    most = std::max(most, d);
                }
                if (most <= SAME) continue;
                a.x0 = std::min(a.x0, x);
                a.x1 = std::max(a.x1, std::min(x + SQUARE, sw));
                a.y0 = std::min(a.y0, y / SQUARE * SQUARE);
                a.y1 = std::max(a.y1, std::min((y / SQUARE + 1) * SQUARE, sh));
            }
        }
        return a;
    }

    // What the last picture was drawn from, as far as it was drawn anew: small
    // changes add up here until they count.
    Pixels shown;

    void take(const uint32_t* in) {
        auto job = std::make_shared<Job>();
        job->drawn = drawn;
        job->part = {0, 0, sw, sh};
        if (last && last->drawn == drawn) {
            Area a = changed(in, shown);
            if (!a.empty()) a = a.grown(SPREAD, sw, sh);
            // (Not worth the seams for nearly all of it.)
            if (a.empty() || (int64_t)a.w() * a.h() * 10 < (int64_t)sw * sh * 7) {
                job->part = a;
                job->before = last;
            }
        }
        shown.resize((size_t)sw * sh);
        for (int y = job->part.y0; y < job->part.y1; y++)
            memcpy(shown.data() + (size_t)y * sw + job->part.x0,
                   in + (size_t)y * w + job->part.x0, (size_t)job->part.w() * 4);
        if (job->part.empty()) {
            // The very same: nothing to draw.
            under_way.push_back(last);
            return;
        }
        job->in = std::make_shared<Pixels>(shown);
        {
            std::lock_guard<std::mutex> l(lock);
            waiting.push_back(job);
        }
        news.notify_all();
        under_way.push_back(job);
        last = job;
    }

    // Whether a picture comes well before the place sought. (The one just
    // before it may be the one shown there.)
    bool too_early(double time) {
        if (from <= ALWAYS) {
            if (sought > ALWAYS && ++since == SETTLED) {
                double mine = sought;
                begins.compare_exchange_strong(mine, ALWAYS);
            }
            return false;
        }
        double apart = time_before == ALWAYS ? 1 : time - time_before;
        time_before = time;
        if (time < from - std::max(2.5 * apart, 0.1) && seconds() - made < PATIENCE) return true;
        from = ALWAYS;
        return false;
    }

    void update(double time, const uint32_t* in, uint32_t* o) {
        if (sw < 1 || sh < 1) {
            memcpy(o, in, (size_t)w * h * 4);
            return;
        }
        while ((int)workers.size() < WORKERS) workers.emplace_back([this] { work(); });
        if (too_early(time)) {
            auto job = std::make_shared<Job>();
            job->passed = true;
            under_way.push_back(job);
        } else {
            take(in);
        }
        if ((int)under_way.size() <= DELAY) {
            // (Dropped by the caller.)
            memset(o, 0, (size_t)w * h * 4);
            return;
        }
        auto job = under_way.front();
        under_way.pop_front();
        if (job->passed) {
            memcpy(o, in, (size_t)w * h * 4);
            return;
        }
        std::shared_ptr<const Pixels> out;
        {
            std::unique_lock<std::mutex> l(lock);
            news.wait(l, [&] { return job->out != nullptr; });
            out = job->out;
        }
        for (int y = 0; y < h; y++) {
            const uint32_t* from =
                out->data() + (size_t)std::min(y, sh * LARGER - 1) * sw * LARGER;
            memcpy(o + (size_t)y * w, from, (size_t)sw * LARGER * 4);
            // (What an odd size leaves over at the edge.)
            for (int x = sw * LARGER; x < w; x++) o[(size_t)y * w + x] = from[sw * LARGER - 1];
        }
    }
};

}  // namespace

// For the app, before it seeks: the pictures before this time are not to be drawn.
API void viddy_esrgan_from(double time) { begins = time; }

// For the app: how many pixels of a video a second the GPU redraws, about; 0 if
// it can't. Takes about half a second.
API double viddy_esrgan_speed(int drawn) {
    if (!gpu()) return 0;
    const Network& n = network(drawn != 0);
    Artist artist;
    ncnn::Mat out;
    auto time = [&](int w, int h) {
        Pixels p((size_t)w * h, 0xff808080);
        double start = seconds();
        return artist.draw(n, p.data(), w, {0, 0, w, h}, out) ? seconds() - start : -1.0;
    };
    // (A GPU at rest takes a moment to get going.)
    double start = seconds(), took;
    int w = 320, h = 180;
    do {
        if ((took = time(w, h)) < 0) return 0;
        // (No GPU at all, but the processor in its place.)
        if (took > 1) return w * h / took;
    } while (seconds() - start < 0.15);
    if (took < 0.02) {
        w = 960, h = 540;
        if (time(w, h) < 0) return 0;
    }
    int count = 0;
    start = seconds();
    do {
        if (time(w, h) < 0) return 0;
        count++;
    } while (seconds() - start < 0.25);
    return (double)w * h * count / (seconds() - start);
}

API int f0r_init() { return 1; }
API void f0r_deinit() {}
API void f0r_get_plugin_info(f0r_plugin_info_t* i) {
    i->name = "viddy_esrgan";
    i->author = "Lunar Magma";
    i->plugin_type = 0;  // filter
    i->color_model = 1;  // RGBA8888
    i->frei0r_version = 1;
    i->major_version = 1;
    i->minor_version = 0;
    i->num_params = 1;
    i->explanation = "Real-ESRGAN upscaling of the picture in the upper left quarter";
}
API void f0r_get_param_info(f0r_param_info_t* i, int) {
    i->name = "drawn";
    i->type = 0;  // bool
    i->explanation = "The network for drawn video";
}
API f0r_instance_t f0r_construct(unsigned int w, unsigned int h) {
    if (!gpu()) return nullptr;
    return new Upscaler((int)w, (int)h);
}
API void f0r_destruct(f0r_instance_t p) { delete (Upscaler*)p; }
API void f0r_set_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    if (index == 0) ((Upscaler*)p)->drawn = *(double*)v >= 0.5;
}
API void f0r_get_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    if (index == 0) *(double*)v = ((Upscaler*)p)->drawn ? 1.0 : 0.0;
}
API void f0r_update(f0r_instance_t p, double time, const uint32_t* in, uint32_t* out) {
    ((Upscaler*)p)->update(time, in, out);
}
