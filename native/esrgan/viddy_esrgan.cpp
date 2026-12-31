// Upscaling with the compact Real-ESRGAN networks as a frei0r filter, so FFmpeg
// runs it both for playback (through mpv's lavfi bridge) and for export.
//
// A frei0r filter gives a picture of the size it takes. So the picture is made
// twice the size before this filter, by repeating each pixel
// (scale=...:flags=neighbor); the filter takes back the small one, every second
// pixel of every second row, and draws the large one in its place.
//
// Parameter: "drawn" (the network for drawn video, not the one for film).
//
// The networks are in ../models/esrgan, seen from this library's folder; made
// by convert.py, they draw twice the size.

#include <dlfcn.h>
#include <stdint.h>
#include <string.h>

#include <algorithm>
#include <mutex>
#include <string>

#include "gpu.h"
#include "net.h"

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
    return p + "/../models/esrgan/";
}

struct Upscaler {
    int w, h;
    bool drawn = false;
    ncnn::Net* net = nullptr;
    bool loaded_drawn = false, works = false;

    Upscaler(int w, int h) : w(w), h(h) {}
    ~Upscaler() { delete net; }

    void ensure() {
        if (net && loaded_drawn == drawn) return;
        delete net;
        net = new ncnn::Net;
        net->opt.use_vulkan_compute = true;
        // (Where the GPU has them.)
        net->opt.use_fp16_packed = true;
        net->opt.use_fp16_storage = true;
        net->opt.use_fp16_arithmetic = true;
        net->set_vulkan_device(pick_gpu());
        std::string m = model_dir() + (drawn ? "drawn" : "film");
        works = net->load_param((m + ".param").c_str()) == 0 &&
                net->load_model((m + ".bin").c_str()) == 0;
        loaded_drawn = drawn;
    }

    bool draw(const uint32_t* in, uint32_t* o) {
        int sw = w / LARGER, sh = h / LARGER;
        if (sw < 1 || sh < 1) return false;
        ensure();
        if (!works) return false;
        int pw = sw + 2 * AROUND, ph = sh + 2 * AROUND;
        ncnn::Mat a(pw, ph, 3);
        if (a.empty()) return false;
        float* to[3] = {a.channel(0), a.channel(1), a.channel(2)};
        for (int y = 0; y < ph; y++) {
            const uint32_t* row = in + (size_t)std::clamp(y - AROUND, 0, sh - 1) * LARGER * w;
            for (int x = 0; x < pw; x++) {
                const uint8_t* s =
                    (const uint8_t*)(row + std::clamp(x - AROUND, 0, sw - 1) * LARGER);
                for (int i = 0; i < 3; i++) *to[i]++ = s[i] / 255.f;
            }
        }
        ncnn::Mat b;
        ncnn::Extractor ex = net->create_extractor();
        if (ex.input("in0", a) != 0 || ex.extract("out0", b) != 0) return false;
        if (b.w != pw * LARGER || b.h != ph * LARGER || b.c != 3) return false;
        const int skip = AROUND * LARGER;
        const float* c[3] = {b.channel(0), b.channel(1), b.channel(2)};
        for (int y = 0; y < sh * LARGER; y++) {
            size_t at = (size_t)(y + skip) * b.w + skip;
            const float *r = c[0] + at, *g = c[1] + at, *l = c[2] + at;
            // The networks draw the difference to the repeated pixels.
            const uint8_t* s = (const uint8_t*)(in + (size_t)y * w);
            uint8_t* d = (uint8_t*)(o + (size_t)y * w);
            auto byte = [](uint8_t was, float v) {
                return (uint8_t)std::min(std::max(was + v * 255.f + 0.5f, 0.f), 255.f);
            };
            for (int x = 0; x < sw * LARGER; x++) {
                d[x * 4] = byte(s[x * 4], r[x]);
                d[x * 4 + 1] = byte(s[x * 4 + 1], g[x]);
                d[x * 4 + 2] = byte(s[x * 4 + 2], l[x]);
                d[x * 4 + 3] = 255;
            }
        }
        return true;
    }

    void update(const uint32_t* in, uint32_t* o) {
        // (Also what an odd size leaves over at the edge, and all of it if the
        // GPU has not the memory.)
        memcpy(o, in, (size_t)w * h * 4);
        draw(in, o);
    }
};

}  // namespace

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
    i->name = "viddy_esrgan";
    i->author = "Lunar Magma";
    i->plugin_type = 0;  // filter
    i->color_model = 1;  // RGBA8888
    i->frei0r_version = 1;
    i->major_version = 1;
    i->minor_version = 0;
    i->num_params = 1;
    i->explanation = "Real-ESRGAN upscaling of a picture whose pixels were doubled";
}
API void f0r_get_param_info(f0r_param_info_t* i, int) {
    i->name = "drawn";
    i->type = 0;  // bool
    i->explanation = "The network for drawn video";
}
API f0r_instance_t f0r_construct(unsigned int w, unsigned int h) {
    if (pick_gpu() < 0) return nullptr;
    return new Upscaler((int)w, (int)h);
}
API void f0r_destruct(f0r_instance_t p) { delete (Upscaler*)p; }
API void f0r_set_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    if (index == 0) ((Upscaler*)p)->drawn = *(double*)v >= 0.5;
}
API void f0r_get_param_value(f0r_instance_t p, f0r_param_t v, int index) {
    if (index == 0) *(double*)v = ((Upscaler*)p)->drawn ? 1.0 : 0.0;
}
API void f0r_update(f0r_instance_t p, double, const uint32_t* in, uint32_t* out) {
    ((Upscaler*)p)->update(in, out);
}
