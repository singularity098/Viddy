// The little of VapourSynth that MVTools needs to run without it: frames,
// maps of properties, and filters that ask each other for frames. MVTools'
// own code stays as it is.
#pragma once

#include <VapourSynth4.h>

#include <atomic>
#include <condition_variable>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

struct VSMap {
    struct Entry {
        std::vector<int64_t> ints;
        std::vector<double> floats;
        std::vector<std::shared_ptr<const std::string>> data;
        std::vector<VSNode*> nodes;
    };
    std::map<std::string, Entry> entries;
    std::string error;

    VSMap() = default;
    VSMap(const VSMap& o);
    VSMap& operator=(const VSMap&) = delete;
    ~VSMap() { clear(); }
    void clear();
};

struct VSFrame {
    std::atomic<int> refs{1};
    VSVideoFormat format{};
    int w[3]{}, h[3]{};
    ptrdiff_t stride[3]{};
    std::shared_ptr<uint8_t> plane[3];
    VSMap props;
};

struct VSNode {
    std::atomic<int> refs{1};
    std::string name;
    VSVideoInfo vi{};
    VSFilterGetFrame make = nullptr;
    VSFilterFree free = nullptr;
    void* data = nullptr;
    VSCore* core = nullptr;
    // How many of its frames there are to one of the video.
    int rate = 1;

    // What was made, until `forget`: several ask for the same.
    struct Made {
        const VSFrame* frame = nullptr;
        bool done = false;
    };
    std::mutex lock;
    std::condition_variable news;
    std::map<int, Made> made;
};

struct VSCore {
    // The filters there are now, in the order they were made.
    std::vector<VSNode*> nodes;
};

namespace host {

const VSAPI* api();

// A frame of one plane of bytes, its lines without gaps between them.
VSFrame* new_frame(int w, int h);

// A clip of such frames, which are put in with `put`.
VSNode* source(VSCore* core, int w, int h);
// Takes over the caller's hold of the frame.
void put(VSNode* source, int n, const VSFrame* frame);

// Another, whose frames `make` makes; `data` stays the caller's.
VSNode* filter(VSCore* core, int w, int h, VSFilterGetFrame make, void* data);

// One of MVTools' functions; null (and why) if it refuses. The arguments are
// taken over.
VSNode* call(VSCore* core, const char* function, VSMap* args, std::string& why);

// A frame, made now unless it was, or is being made by another thread. To be
// freed; null if it can't be made.
const VSFrame* get(VSNode* node, int n);

// What belongs to the video's frames before this one is not asked for again, by
// any thread.
void forget(VSCore* core, int before);

// Gives back the memory kept for more frames.
void tidy();

}  // namespace host
