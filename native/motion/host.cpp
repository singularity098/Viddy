#include "host.h"

#include <algorithm>
#include <climits>
#include <cstdio>
#include <cstdlib>
#include <cstring>

// MVTools' own, of which only these are built.
void mvsuperRegister(VSPlugin* plugin, const VSPLUGINAPI* api);
void mvanalyseRegister(VSPlugin* plugin, const VSPLUGINAPI* api);
uint32_t cpu_detect(void);
uint32_t g_cpuinfo = 0;

struct VSPlugin {};

struct VSFrameContext {
    struct Got {
        VSNode* node;
        int n;
        const VSFrame* frame;
    };
    std::vector<Got> got;
    bool failed = false;
};

namespace {

const VSAPI* vs = host::api();

VSPlugin mvtools;

// --------------------------------------------------------------- frames

// The memory of frames is large and always of the same few sizes: used again,
// as new pages from the system take longer to get than to fill.
struct Pool {
    std::mutex lock;
    std::multimap<size_t, uint8_t*> spare;
    size_t held = 0;

    static constexpr size_t MOST = 256u << 20;

    std::shared_ptr<uint8_t> get(size_t size) {
        uint8_t* p = nullptr;
        {
            std::lock_guard<std::mutex> l(lock);
            auto it = spare.find(size);
            if (it != spare.end()) {
                p = it->second;
                spare.erase(it);
                held -= size;
            }
        }
        // (A little more: vector code may read past the end.)
        if (!p && posix_memalign((void**)&p, 64, size + 64)) abort();
        return std::shared_ptr<uint8_t>(p, [this, size](uint8_t* p) { put(p, size); });
    }
    void put(uint8_t* p, size_t size) {
        std::lock_guard<std::mutex> l(lock);
        if (held + size > MOST) {
            ::free(p);
        } else {
            spare.emplace(size, p);
            held += size;
        }
    }
    void clear() {
        std::lock_guard<std::mutex> l(lock);
        for (auto& s : spare) ::free(s.second);
        spare.clear();
        held = 0;
    }
};
Pool& pool() {
    // (Never destroyed: frames may outlive everything else at the exit.)
    static Pool* p = new Pool;
    return *p;
}

size_t bytes(const VSFrame* f, int p) { return (size_t)f->stride[p] * f->h[p]; }

VSFrame* VS_CC new_video_frame(const VSVideoFormat* format, int w, int h, const VSFrame* props,
                               VSCore*) VS_NOEXCEPT {
    auto f = props ? new VSFrame{{1}, {}, {}, {}, {}, {}, VSMap(props->props)} : new VSFrame;
    f->format = *format;
    for (int p = 0; p < format->numPlanes; p++) {
        f->w[p] = p ? w >> format->subSamplingW : w;
        f->h[p] = p ? h >> format->subSamplingH : h;
        f->stride[p] = ((ptrdiff_t)f->w[p] * format->bytesPerSample + 63) & ~(ptrdiff_t)63;
        f->plane[p] = pool().get(bytes(f, p));
    }
    return f;
}
void VS_CC free_frame(const VSFrame* f) VS_NOEXCEPT {
    if (f && --const_cast<VSFrame*>(f)->refs == 0) delete f;
}
const VSFrame* VS_CC add_frame_ref(const VSFrame* f) VS_NOEXCEPT {
    const_cast<VSFrame*>(f)->refs++;
    return f;
}
// (The planes are only copied should one write to them.)
VSFrame* VS_CC copy_frame(const VSFrame* f, VSCore*) VS_NOEXCEPT {
    auto c = new VSFrame{{1}, f->format, {}, {}, {}, {}, VSMap(f->props)};
    for (int p = 0; p < 3; p++) {
        c->w[p] = f->w[p];
        c->h[p] = f->h[p];
        c->stride[p] = f->stride[p];
        c->plane[p] = f->plane[p];
    }
    return c;
}
uint8_t* VS_CC write_ptr(VSFrame* f, int p) VS_NOEXCEPT {
    if (p < 0 || p >= f->format.numPlanes) return nullptr;
    if (f->plane[p].use_count() > 1) {
        auto mine = pool().get(bytes(f, p));
        memcpy(mine.get(), f->plane[p].get(), bytes(f, p));
        f->plane[p] = mine;
    }
    return f->plane[p].get();
}
const uint8_t* VS_CC read_ptr(const VSFrame* f, int p) VS_NOEXCEPT {
    return p < 0 || p >= f->format.numPlanes ? nullptr : f->plane[p].get();
}

// ----------------------------------------------------------------- maps

const VSMap::Entry* entry(const VSMap* m, const char* key) {
    auto it = m->entries.find(key);
    return it == m->entries.end() ? nullptr : &it->second;
}
template <class T>
const T* value(const VSMap* m, const char* key, int i, int* error,
               std::vector<T> VSMap::Entry::*kind) {
    const VSMap::Entry* e = entry(m, key);
    const T* v = e && i >= 0 && (size_t)i < (e->*kind).size() ? &(e->*kind)[i] : nullptr;
    if (error) *error = v ? 0 : e ? peIndex : peUnset;
    return v;
}
int64_t VS_CC map_int(const VSMap* m, const char* key, int i, int* error) VS_NOEXCEPT {
    auto v = value(m, key, i, error, &VSMap::Entry::ints);
    return v ? *v : 0;
}
int VS_CC map_int_saturated(const VSMap* m, const char* key, int i, int* error) VS_NOEXCEPT {
    return (int)std::clamp<int64_t>(map_int(m, key, i, error), INT_MIN, INT_MAX);
}
double VS_CC map_float(const VSMap* m, const char* key, int i, int* error) VS_NOEXCEPT {
    auto v = value(m, key, i, error, &VSMap::Entry::floats);
    return v ? *v : 0;
}
const char* VS_CC map_data(const VSMap* m, const char* key, int i, int* error) VS_NOEXCEPT {
    auto v = value(m, key, i, error, &VSMap::Entry::data);
    return v ? (*v)->data() : nullptr;
}
int VS_CC map_data_size(const VSMap* m, const char* key, int i, int* error) VS_NOEXCEPT {
    auto v = value(m, key, i, error, &VSMap::Entry::data);
    return v ? (int)(*v)->size() : -1;
}
VSNode* VS_CC add_node_ref(VSNode* n) VS_NOEXCEPT {
    n->refs++;
    return n;
}
VSNode* VS_CC map_node(const VSMap* m, const char* key, int i, int* error) VS_NOEXCEPT {
    auto v = value(m, key, i, error, &VSMap::Entry::nodes);
    return v ? add_node_ref(*v) : nullptr;
}
VSMap::Entry& to_set(VSMap* m, const char* key, int append) {
    if (append == maReplace) {
        auto it = m->entries.find(key);
        if (it != m->entries.end()) {
            for (VSNode* n : it->second.nodes) vs->freeNode(n);
            m->entries.erase(it);
        }
    }
    return m->entries[key];
}
int VS_CC set_int(VSMap* m, const char* key, int64_t v, int append) VS_NOEXCEPT {
    to_set(m, key, append).ints.push_back(v);
    return 0;
}
int VS_CC set_float(VSMap* m, const char* key, double v, int append) VS_NOEXCEPT {
    to_set(m, key, append).floats.push_back(v);
    return 0;
}
int VS_CC set_data(VSMap* m, const char* key, const char* d, int size, int, int append)
    VS_NOEXCEPT {
    auto s = std::make_shared<const std::string>(d, size < 0 ? strlen(d) : (size_t)size);
    to_set(m, key, append).data.push_back(s);
    return 0;
}
int VS_CC consume_node(VSMap* m, const char* key, VSNode* n, int append) VS_NOEXCEPT {
    to_set(m, key, append).nodes.push_back(n);
    return 0;
}
int VS_CC set_node(VSMap* m, const char* key, VSNode* n, int append) VS_NOEXCEPT {
    return consume_node(m, key, add_node_ref(n), append);
}

// -------------------------------------------------------------- filters

void VS_CC free_node(VSNode* n) VS_NOEXCEPT {
    if (!n || --n->refs) return;
    auto& all = n->core->nodes;
    all.erase(std::remove(all.begin(), all.end(), n), all.end());
    for (auto& m : n->made) free_frame(m.second.frame);
    if (n->free) n->free(n->data, n->core, vs);
    delete n;
}
void VS_CC create_video_filter(VSMap* out, const char* name, const VSVideoInfo* vi,
                               VSFilterGetFrame make, VSFilterFree free, int,
                               const VSFilterDependency*, int, void* data, VSCore* core)
    VS_NOEXCEPT {
    auto n = new VSNode;
    n->name = name;
    n->vi = *vi;
    n->make = make;
    n->free = free;
    n->data = data;
    n->core = core;
    core->nodes.push_back(n);
    consume_node(out, "clip", n, maAppend);
}
int within(const VSNode* node, int n) { return std::clamp(n, 0, node->vi.numFrames - 1); }

void VS_CC request_frame(int n, VSNode* node, VSFrameContext* c) VS_NOEXCEPT {
    n = within(node, n);
    for (auto& g : c->got)
        if (g.node == node && g.n == n) return;
    const VSFrame* f = host::get(node, n);
    if (!f) c->failed = true;
    c->got.push_back({node, n, f});
}
const VSFrame* VS_CC get_frame_filter(int n, VSNode* node, VSFrameContext* c) VS_NOEXCEPT {
    n = within(node, n);
    for (auto& g : c->got)
        if (g.node == node && g.n == n) return g.frame ? add_frame_ref(g.frame) : nullptr;
    return nullptr;
}
const VSFrame* VS_CC get_frame(int n, VSNode* node, char* why, int size) VS_NOEXCEPT {
    const VSFrame* f = host::get(node, within(node, n));
    if (!f && why && size > 0) snprintf(why, size, "%s", "no such frame");
    return f;
}

struct Function {
    VSPublicFunction run;
    void* data;
};
std::map<std::string, Function> functions;

int VS_CC register_function(const char* name, const char*, const char*, VSPublicFunction run,
                            void* data, VSPlugin*) VS_NOEXCEPT {
    functions[name] = {run, data};
    return 1;
}

VSMap* run(VSCore* core, const char* name, const VSMap* args) {
    static std::once_flag once;
    std::call_once(once, [] {
        static VSPLUGINAPI p{};
        p.registerFunction = register_function;
        g_cpuinfo = cpu_detect();
        mvsuperRegister(&mvtools, &p);
        mvanalyseRegister(&mvtools, &p);
    });
    auto out = new VSMap;
    auto f = functions.find(name);
    if (f == functions.end())
        out->error = std::string("no function ") + name;
    else
        f->second.run(args, out, f->second.data, core, vs);
    return out;
}

VSAPI make_api() {
    VSAPI a{};
    a.createVideoFilter = create_video_filter;
    a.freeNode = free_node;
    a.addNodeRef = add_node_ref;
    a.getVideoInfo = [](VSNode* n) VS_NOEXCEPT -> const VSVideoInfo* { return &n->vi; };
    a.newVideoFrame = new_video_frame;
    a.freeFrame = free_frame;
    a.addFrameRef = add_frame_ref;
    a.copyFrame = copy_frame;
    a.getFramePropertiesRO = [](const VSFrame* f) VS_NOEXCEPT { return &f->props; };
    a.getFramePropertiesRW = [](VSFrame* f) VS_NOEXCEPT { return &f->props; };
    a.getStride = [](const VSFrame* f, int p) VS_NOEXCEPT { return f->stride[p]; };
    a.getReadPtr = read_ptr;
    a.getWritePtr = write_ptr;
    a.getVideoFrameFormat = [](const VSFrame* f) VS_NOEXCEPT -> const VSVideoFormat* {
        return &f->format;
    };
    a.getFrameWidth = [](const VSFrame* f, int p) VS_NOEXCEPT { return f->w[p]; };
    a.getFrameHeight = [](const VSFrame* f, int p) VS_NOEXCEPT { return f->h[p]; };
    a.getFrame = get_frame;
    a.getFrameFilter = get_frame_filter;
    a.requestFrameFilter = request_frame;
    a.setFilterError = [](const char*, VSFrameContext* c) VS_NOEXCEPT { c->failed = true; };
    a.createMap = []() VS_NOEXCEPT { return new VSMap; };
    a.freeMap = [](VSMap* m) VS_NOEXCEPT { delete m; };
    a.clearMap = [](VSMap* m) VS_NOEXCEPT { m->clear(); };
    a.mapSetError = [](VSMap* m, const char* e) VS_NOEXCEPT {
        m->clear();
        m->error = e && *e ? e : "?";
    };
    a.mapGetError = [](const VSMap* m) VS_NOEXCEPT -> const char* {
        return m->error.empty() ? nullptr : m->error.c_str();
    };
    a.mapGetInt = map_int;
    a.mapGetIntSaturated = map_int_saturated;
    a.mapGetFloat = map_float;
    a.mapGetData = map_data;
    a.mapGetDataSize = map_data_size;
    a.mapGetNode = map_node;
    a.mapSetInt = set_int;
    a.mapSetFloat = set_float;
    a.mapSetData = set_data;
    a.mapSetNode = set_node;
    a.mapConsumeNode = consume_node;
    return a;
}

}  // namespace

VSMap::VSMap(const VSMap& o) : entries(o.entries), error(o.error) {
    for (auto& e : entries)
        for (VSNode* n : e.second.nodes) n->refs++;
}
void VSMap::clear() {
    for (auto& e : entries)
        for (VSNode* n : e.second.nodes) free_node(n);
    entries.clear();
    error.clear();
}

namespace host {

const VSAPI* api() {
    static const VSAPI a = make_api();
    return &a;
}

static const VSVideoFormat PLANE = {cfGray, stInteger, 8, 1, 0, 0, 1};

VSFrame* new_frame(int w, int h) {
    auto f = new VSFrame;
    f->format = PLANE;
    f->w[0] = w;
    f->h[0] = h;
    f->stride[0] = w;
    f->plane[0] = pool().get(bytes(f, 0));
    return f;
}

VSNode* filter(VSCore* core, int w, int h, VSFilterGetFrame make, void* data) {
    auto n = new VSNode;
    // (One frame a second, and more of them than any video has.)
    n->vi = {PLANE, 1, 1, w, h, INT_MAX / 16};
    n->make = make;
    n->data = data;
    n->core = core;
    core->nodes.push_back(n);
    return n;
}
VSNode* source(VSCore* core, int w, int h) { return filter(core, w, h, nullptr, nullptr); }

void put(VSNode* s, int n, const VSFrame* frame) {
    std::lock_guard<std::mutex> l(s->lock);
    s->made[n] = {frame, true};
}

VSNode* call(VSCore* core, const char* function, VSMap* args, std::string& why) {
    VSMap* out = run(core, function, args);
    delete args;
    VSNode* n = map_node(out, "clip", 0, nullptr);
    if (!n) why = std::string(function) + ": " + out->error;
    delete out;
    return n;
}

const VSFrame* get(VSNode* node, int n) {
    std::unique_lock<std::mutex> l(node->lock);
    auto it = node->made.find(n);
    if (it != node->made.end()) {
        node->news.wait(l, [&] { return it->second.done; });
        return it->second.frame ? add_frame_ref(it->second.frame) : nullptr;
    }
    // A source has what was put in.
    if (!node->make) return nullptr;
    auto& mine = node->made[n];
    l.unlock();

    VSFrameContext c;
    void* own[4] = {};
    const VSFrame* f = node->make(n, arInitial, node->data, own, &c, node->core, vs);
    if (!f && !c.failed)
        f = node->make(n, arAllFramesReady, node->data, own, &c, node->core, vs);
    for (auto& g : c.got) free_frame(g.frame);

    l.lock();
    mine.frame = f;
    mine.done = true;
    if (f) add_frame_ref(f);
    node->news.notify_all();
    return f;
}

void forget(VSCore* core, int before) {
    std::vector<const VSFrame*> old;
    for (VSNode* n : core->nodes) {
        std::lock_guard<std::mutex> l(n->lock);
        while (!n->made.empty() && n->made.begin()->first < before * n->rate &&
               n->made.begin()->second.done) {
            old.push_back(n->made.begin()->second.frame);
            n->made.erase(n->made.begin());
        }
    }
    for (auto f : old) free_frame(f);
}

void tidy() { pool().clear(); }

}  // namespace host
