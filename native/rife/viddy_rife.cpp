// RIFE motion interpolation as a frei0r filter, so FFmpeg runs it both for
// playback (through mpv's lavfi bridge) and for export.
//
// FFmpeg's frei0r wrapper is one frame in, one frame out. So the frame rate is
// multiplied before this filter (fps=N*source), which repeats every frame N
// times, and this filter replaces the repeats: with P the frame before and C
// the current one, repeat k of C becomes RIFE(P, C, (k+1)/N), and the last one
// is C itself. That delays the picture by N-1 output frames, which the caller
// takes back with setpts.
//
// Parameters: "multiplier" (N) and "half" (estimate motion at half size,
// several times faster on large frames).
//
// The model is in ../models/rife, seen from this library's folder.

#include <dlfcn.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <algorithm>
#include <mutex>
#include <string>
#include <vector>

#include "gpu.h"
#include "rife.h"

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

std::mutex gpu_lock;
int gpu_users = 0;

int pick_gpu() {
    if (ncnn::get_gpu_count() < 1) return -1;
    return ncnn::get_default_gpu_index();
}

std::string model_dir() {
    Dl_info info;
    if (!dladdr((void*)&model_dir, &info) || !info.dli_fname) return "";
    std::string p = info.dli_fname;
    size_t slash = p.rfind('/');
    p = slash == std::string::npos ? "." : p.substr(0, slash);
    return p + "/../models/rife";
}

struct Interpolator {
    int w, h;
    int n = 2;
    bool half = false;
    RIFE* rife = nullptr;
    bool loaded_half = false;
    // Packed RGB, as RIFE wants it.
    std::vector<uint8_t> prev, cur, out;
    std::vector<uint32_t> last_in;
    bool have_prev = false, have_cur = false;
    bool cut = false;
    int k = 0;

    Interpolator(int w, int h) : w(w), h(h) {
        size_t n = (size_t)w * h;
        prev.resize(n * 3);
        cur.resize(n * 3);
        out.resize(n * 3);
        last_in.resize(n);
    }
    ~Interpolator() { delete rife; }

    void ensure() {
        if (rife && loaded_half == half) return;
        delete rife;
        rife = new RIFE(pick_gpu(), false, false, half, 1, false, true);
        rife->load(model_dir());
        loaded_half = half;
    }

    // Another scene: nothing to interpolate between, the picture just changes.
    bool scene_change() const {
        uint64_t sum = 0, count = 0;
        size_t step = std::max<size_t>(1, prev.size() / 60000) | 1;
        for (size_t i = 0; i < prev.size(); i += step, count++)
            sum += (uint64_t)abs((int)prev[i] - (int)cur[i]);
        return count && sum > count * 48;
    }

    void to_rgb(const uint32_t* in, std::vector<uint8_t>& rgb) const {
        const uint8_t* s = (const uint8_t*)in;
        uint8_t* d = rgb.data();
        for (size_t i = 0, n = (size_t)w * h; i < n; i++, s += 4, d += 3) {
            d[0] = s[0];
            d[1] = s[1];
            d[2] = s[2];
        }
    }
    void from_rgb(const std::vector<uint8_t>& rgb, uint32_t* o) const {
        const uint8_t* s = rgb.data();
        uint8_t* d = (uint8_t*)o;
        for (size_t i = 0, n = (size_t)w * h; i < n; i++, s += 3, d += 4) {
            d[0] = s[0];
            d[1] = s[1];
            d[2] = s[2];
            d[3] = 255;
        }
    }

    void update(const uint32_t* in, uint32_t* o) {
        size_t bytes = (size_t)w * h * 4;
        bool same = have_cur && k < n - 1 && !memcmp(in, last_in.data(), bytes);
        if (same) {
            k++;
        } else {
            std::swap(prev, cur);
            have_prev = have_cur;
            to_rgb(in, cur);
            memcpy(last_in.data(), in, bytes);
            have_cur = true;
            k = 0;
            cut = have_prev && scene_change();
        }
        if (!have_prev || k >= n - 1) {
            memcpy(o, in, bytes);
            return;
        }
        if (cut) {
            from_rgb(prev, o);
            return;
        }
        ensure();
        ncnn::Mat a(w, h, (void*)prev.data(), (size_t)3, 3);
        ncnn::Mat b(w, h, (void*)cur.data(), (size_t)3, 3);
        ncnn::Mat c(w, h, (void*)out.data(), (size_t)3, 3);
        if (rife->process(a, b, (float)(k + 1) / n, c) != 0) {
            memcpy(o, in, bytes);
            return;
        }
        from_rgb(out, o);
    }
};

}  // namespace

// For the app: the name of the GPU RIFE would run on, or null without one.
API const char* viddy_rife_gpu() {
    static char name[256];
    std::lock_guard<std::mutex> l(gpu_lock);
    if (gpu_users++ == 0) ncnn::create_gpu_instance();
    int i = pick_gpu();
    const char* r = nullptr;
    if (i >= 0) {
        strncpy(name, ncnn::get_gpu_info(i).device_name(), sizeof name - 1);
        r = name;
    }
    if (--gpu_users == 0) ncnn::destroy_gpu_instance();
    return r;
}

API int f0r_init() {
    std::lock_guard<std::mutex> l(gpu_lock);
    if (gpu_users++ == 0) ncnn::create_gpu_instance();
    return 1;
}
API void f0r_deinit() {
    std::lock_guard<std::mutex> l(gpu_lock);
    if (--gpu_users == 0) ncnn::destroy_gpu_instance();
}
API void f0r_get_plugin_info(f0r_plugin_info_t* i) {
    i->name = "viddy_rife";
    i->author = "Lunar Magma";
    i->plugin_type = 0;  // filter
    i->color_model = 1;  // RGBA8888
    i->frei0r_version = 1;
    i->major_version = 1;
    i->minor_version = 0;
    i->num_params = 2;
    i->explanation = "RIFE motion interpolation of repeated frames";
}
API void f0r_get_param_info(f0r_param_info_t* i, int index) {
    i->name = index == 0 ? "multiplier" : "half";
    i->type = index == 0 ? 1 : 0;  // double, bool
    i->explanation = index == 0 ? "How often each frame is repeated"
                                : "Estimate the motion at half size";
}
API f0r_instance_t f0r_construct(unsigned int w, unsigned int h) {
    if (pick_gpu() < 0) return nullptr;
    return new Interpolator((int)w, (int)h);
}
API void f0r_destruct(f0r_instance_t p) { delete (Interpolator*)p; }
API void f0r_set_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    auto* s = (Interpolator*)p;
    double d = *(double*)v;
    if (index == 0) s->n = std::clamp((int)(d + 0.5), 1, 8);
    if (index == 1) s->half = d >= 0.5;
}
API void f0r_get_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    auto* s = (Interpolator*)p;
    *(double*)v = index == 0 ? s->n : s->half ? 1.0 : 0.0;
}
API void f0r_update(f0r_instance_t p, double, const uint32_t* in, uint32_t* out) {
    ((Interpolator*)p)->update(in, out);
}
