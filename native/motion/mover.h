// Makes a picture between two, once it is known where each block goes.
#pragma once

#include <cstdint>
#include <vector>

struct Between {
    // The two pictures (RGBA), and how far from the first the new one is, of 256.
    const uint32_t *left, *right;
    int w, h, time;

    // The blocks: 16 pixels wide and high, one every 8.
    int across, down;
    // Where they go, in half pixels.
    struct Motion {
        std::vector<int16_t> x, y;
    };
    // From the right picture to the left one, and from the left to the right.
    Motion to_left, to_right;
    // The same between the left picture and the one before it, and the right one
    // and the one after: what is covered or uncovered between the two is found
    // there.
    Motion before, after;
    // How much of that there is, going to the left and going to the right.
    std::vector<uint8_t> hidden_left, hidden_right;

    void draw(uint32_t* out) const;
};
