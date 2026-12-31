// This does what MVTools' FlowFPS does with its mask=2 (whose formula it is),
// but moves whole pixels where that goes through the picture once for each of
// its planes, and works out half pixels where they are wanted instead of keeping
// every picture in four times the size: several times quicker, in a fraction of
// the memory.

#include "mover.h"

#include <algorithm>

// (Built for processors with AVX2 and for those without: the loader picks.)
#if defined(__x86_64__) && defined(__GNUC__) && !defined(__clang__)
#define QUICK __attribute__((target_clones("avx2", "default")))
#else
#define QUICK
#endif
#define INLINE inline __attribute__((always_inline))

namespace {

const int STEP = 8;

// Where a pixel is among the middles of the blocks (at 8, 16, 24...): the one
// before it, and how far from that to the next, in sixteenths.
struct Place {
    int block, part;
};
INLINE Place place(int at, int blocks) {
    int p = 2 * at + 1 - 2 * STEP;
    if (p < 0) return {0, 0};
    if (p >> 4 >= blocks - 1) return {blocks - 1, 0};
    return {p >> 4, p & 15};
}

// One line of what the blocks say, for each pixel: `row` between the blocks of
// this line and those of the next, already times 16. The result is times 256.
template <class T>
INLINE void spread(const int32_t* row, int blocks, int w, T* to, int shift) {
    const int32_t half = 1 << (shift - 1);
    int x = 0;
    for (; x < std::min(STEP, w); x++) to[x] = (T)((row[0] * 16 + half) >> shift);
    for (int b = 0; b + 1 < blocks && x + STEP <= w; b++, x += STEP) {
        const int32_t from = row[b] * 16 + half, slope = row[b + 1] - row[b];
        for (int i = 0; i < STEP; i++) to[x + i] = (T)((from + slope * (2 * i + 1)) >> shift);
    }
    for (; x < w; x++) {
        Place p = place(x, blocks);
        const int32_t next = row[std::min(p.block + 1, blocks - 1)];
        to[x] = (T)((row[p.block] * 16 + (next - row[p.block]) * p.part + half) >> shift);
    }
}

template <class T>
INLINE void between(const T* blocks, int across, Place p, int times, int32_t* row) {
    const T* one = blocks + (size_t)p.block * across;
    const T* next = p.part ? one + across : one;
    for (int i = 0; i < across; i++)
        row[i] = (one[i] * (16 - p.part) + next[i] * p.part) * times;
}

INLINE uint32_t mean(uint32_t a, uint32_t b) {
    return (a | b) - (((a ^ b) >> 1) & 0x7f7f7f7fu);
}

// The pixels of a line, each fetched from where it was.
INLINE void fetch(const Between& p, const uint32_t* from, const int32_t* vx, const int32_t* vy,
                  int y, int32_t* at, uint32_t* to) {
    const int w = p.w, most_x = 2 * w - 2, most_y = 2 * p.h - 2;
    // (Never outside the picture: at the last pixels, nothing lies between.)
    int32_t* parts = at + w;
    for (int x = 0; x < w; x++) {
        const int px = std::clamp(2 * x + vx[x], 0, most_x);
        const int py = std::clamp(2 * y + vy[x], 0, most_y);
        at[x] = (py >> 1) * w + (px >> 1);
        parts[x] = (px & 1) | (py & 1) << 1;
    }
    for (int x = 0; x < w; x++) {
        const uint32_t* s = from + at[x];
        const int right = parts[x] & 1, below = (parts[x] >> 1) * w;
        to[x] = mean(mean(s[0], s[right]), mean(s[below], s[below + right]));
    }
}

QUICK void combine(int n, int time, const uint8_t* __restrict l, const uint8_t* __restrict r,
                   const uint8_t* __restrict before, const uint8_t* __restrict after,
                   const uint8_t* __restrict hidden_left, const uint8_t* __restrict hidden_right,
                   uint8_t* __restrict out) {
    const uint16_t t = (uint16_t)time, s = (uint16_t)(256 - time);
    for (int i = 0; i < n; i++) {
        // What the pictures further off say counts only between what these two do.
        const uint8_t least = std::min(l[i], r[i]), most = std::max(l[i], r[i]);
        const uint8_t a = std::max(least, std::min(after[i], most));
        const uint8_t b = std::max(least, std::min(before[i], most));
        const uint16_t hl = hidden_left[i], hr = hidden_right[i];
        const uint16_t one = (uint16_t)(a * hl + l[i] * (256 - hl) + 128) >> 8;
        const uint16_t two = (uint16_t)(b * hr + r[i] * (256 - hr) + 128) >> 8;
        out[i] = (uint8_t)((uint16_t)(one * s + two * t + 128) >> 8);
    }
}

QUICK void line(const Between& p, int y, int32_t* __restrict row, int32_t* __restrict vx,
                int32_t* __restrict vy, int32_t* __restrict at, uint32_t* const pixels[4],
                uint8_t* const hidden[2]) {
    const Place v = place(y, p.down);
    const struct {
        const Between::Motion& motion;
        const uint32_t* from;
        int times;
    } all[4] = {{p.to_left, p.left, p.time},
                {p.to_right, p.right, 256 - p.time},
                {p.before, p.left, p.time},
                {p.after, p.right, 256 - p.time}};
    for (int i = 0; i < 4; i++) {
        between(all[i].motion.x.data(), p.across, v, all[i].times, row);
        spread(row, p.across, p.w, vx, 16);
        between(all[i].motion.y.data(), p.across, v, all[i].times, row);
        spread(row, p.across, p.w, vy, 16);
        fetch(p, all[i].from, vx, vy, y, at, pixels[i]);
    }
    const std::vector<uint8_t>* masks[2] = {&p.hidden_left, &p.hidden_right};
    for (int i = 0; i < 2; i++) {
        between(masks[i]->data(), p.across, v, 1, row);
        spread(row, p.across, p.w, vx, 8);
        // (For each colour of a pixel.)
        uint32_t* to = (uint32_t*)hidden[i];
        for (int x = 0; x < p.w; x++) to[x] = (uint32_t)vx[x] * 0x01010101u;
    }
}

}  // namespace

void Between::draw(uint32_t* out) const {
    const size_t n = w;
    std::vector<int32_t> numbers(across + n * 4);
    std::vector<uint32_t> lines(n * 6);
    int32_t *row = numbers.data(), *vx = row + across, *vy = vx + n, *at = vy + n;
    uint32_t* const pixels[4] = {&lines[0], &lines[n], &lines[2 * n], &lines[3 * n]};
    uint8_t* const hidden[2] = {(uint8_t*)&lines[4 * n], (uint8_t*)&lines[5 * n]};
    for (int y = 0; y < h; y++) {
        line(*this, y, row, vx, vy, at, pixels, hidden);
        combine(w * 4, time, (const uint8_t*)pixels[0], (const uint8_t*)pixels[1],
                (const uint8_t*)pixels[2], (const uint8_t*)pixels[3], hidden[0], hidden[1],
                (uint8_t*)(out + (size_t)y * w));
    }
}
