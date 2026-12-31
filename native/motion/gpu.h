// Between::draw on the graphics chip (Vulkan), where there is one that does it
// right and quicker than one of the processor's cores.
#pragma once

#include <cstdint>
#include <memory>

#include "mover.h"

class Gpu {
public:
    // For pictures of this size and that many blocks. Looks for a chip in the
    // background: until it is found, and if none is, `draw` does nothing.
    Gpu(int w, int h, int blocks);
    ~Gpu();

    // Makes the picture between frames `l` and `r` of the video, which are
    // b.left and b.right. False if the processor has to: also when enough are
    // under way here. For any thread.
    bool draw(const Between& b, int l, int r, uint32_t* out);

    // The chip that draws at the moment, or null.
    static const char* name();

private:
    struct Pictures;
    std::unique_ptr<Pictures> all;
};
