// This does what MVTools' FlowFPS does with its mask=2 (whose formula it is),
// but moves whole pixels where that goes through the picture once for each of
// its planes, and works out half pixels where they are wanted instead of keeping
// every picture in four times the size: several times quicker, in a fraction of
// the memory.

#include "mover.h"

#include <algorithm>
#include <cstdlib>
#include <cstring>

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

// A line goes from the middle of one block to that of the next: the first part
// is what lies before the first middle, and the last what follows the last.
INLINE int starts(int part) { return part * STEP; }
INLINE int ends(int part, int blocks, int w) { return part == blocks ? w : (part + 1) * STEP; }

// What the blocks say, for each pixel of such a part: `row` between the blocks of
// this line and those of the next, already times 16. The result is times 256.
INLINE void spread(const int32_t* row, int part, int blocks, int w, int32_t* to, int shift) {
    const int32_t from = row[std::max(part - 1, 0)], next = row[std::min(part, blocks - 1)];
    const int32_t start = from * 16 + (1 << (shift - 1)), slope = next - from;
    const int x = starts(part);
    if (slope) {
        for (int i = 0; i < STEP; i++) to[x + i] = (start + slope * (2 * i + 1)) >> shift;
    } else {
        std::fill(to + x, to + ends(part, blocks, w), start >> shift);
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

// Pixels x to `end` of a line, each fetched from where it was.
INLINE void fetch(const Between& p, const uint32_t* from, const int32_t* vx, const int32_t* vy,
                  int y, int x, int end, int32_t* at, uint32_t* to) {
    const int w = p.w, most_x = 2 * w - 2, most_y = 2 * p.h - 2;
    // (Never outside the picture: at the last pixels, nothing lies between.)
    int32_t* parts = at + w;
    for (int i = x; i < end; i++) {
        const int px = std::clamp(2 * i + vx[i], 0, most_x);
        const int py = std::clamp(2 * y + vy[i], 0, most_y);
        at[i] = (py >> 1) * w + (px >> 1);
        parts[i] = (px & 1) | (py & 1) << 1;
    }
    for (int i = x; i < end; i++) {
        const uint32_t* s = from + at[i];
        const int right = parts[i] & 1, below = (parts[i] >> 1) * w;
        to[i] = mean(mean(s[0], s[right]), mean(s[below], s[below + right]));
    }
}

// The same for pixels that all move alike, and stay inside the picture.
INLINE void fetch_alike(const Between& p, const uint32_t* from, int vx, int vy, int y, int x,
                        int end, uint32_t* to) {
    const int px = 2 * x + vx, py = std::clamp(2 * y + vy, 0, 2 * p.h - 2);
    const uint32_t* s = from + (size_t)(py >> 1) * p.w + (px >> 1) - x;
    const int right = px & 1, below = (py & 1) * p.w;
    if (!right && !below) {
        memcpy(to + x, s + x, (size_t)(end - x) * 4);
    } else if (!right || !below) {
        for (int i = x; i < end; i++) to[i] = mean(s[i], s[i + right + below]);
    } else {
        for (int i = x; i < end; i++)
            to[i] = mean(mean(s[i], s[i + 1]), mean(s[i + below], s[i + below + 1]));
    }
}

// A line of a picture, moved. Parts of it with the same motion at both ends are
// much quicker; those that are not `wanted` (if it is given) are left out.
INLINE void move(const Between& p, const uint32_t* from, const int32_t* row_x,
                 const int32_t* row_y, const uint8_t* wanted, int y, int32_t* vx, int32_t* vy,
                 int32_t* at, uint32_t* to) {
    const int blocks = p.across, w = p.w;
    const auto alike = [&](int part) {
        const int a = std::max(part - 1, 0), b = std::min(part, blocks - 1);
        return row_x[a] == row_x[b] && row_y[a] == row_y[b];
    };
    const auto shift = [](int32_t v) { return (v * 16 + (1 << 15)) >> 16; };
    for (int part = 0; part <= blocks;) {
        const int first = part++;
        if (wanted && !wanted[first]) continue;
        const int x = starts(first);
        if (alike(first)) {
            const int block = std::max(first - 1, 0);
            const int mx = shift(row_x[block]), my = shift(row_y[block]);
            while (part <= blocks && (!wanted || wanted[part]) && alike(part) &&
                   shift(row_x[part - 1]) == mx && shift(row_y[part - 1]) == my)
                part++;
            const int end = ends(part - 1, blocks, w);
            if (2 * x + mx >= 0 && 2 * (end - 1) + mx <= 2 * w - 2 - (mx & 1)) {
                fetch_alike(p, from, mx, my, y, x, end, to);
                continue;
            }
        } else {
            while (part <= blocks && (!wanted || wanted[part]) && !alike(part)) part++;
        }
        for (int i = first; i < part; i++) {
            spread(row_x, i, blocks, w, vx, 16);
            spread(row_y, i, blocks, w, vy, 16);
        }
        fetch(p, from, vx, vy, y, x, ends(part - 1, blocks, w), at, to);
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
                int32_t* __restrict vy, int32_t* __restrict at, uint8_t* __restrict wanted,
                uint32_t* const pixels[4], uint8_t* const hidden[2]) {
    const Place v = place(y, p.down);
    const int blocks = p.across;
    // Where nothing is hidden, what the pictures further off say is not asked:
    // of `before` what is hidden going to the right, and of `after` to the left.
    const std::vector<uint8_t>* masks[2] = {&p.hidden_left, &p.hidden_right};
    uint8_t* const some[2] = {wanted + blocks + 1, wanted};
    for (int i = 0; i < 2; i++) {
        between(masks[i]->data(), blocks, v, 1, row);
        for (int part = 0; part <= blocks; part++) {
            some[i][part] = (row[std::max(part - 1, 0)] | row[std::min(part, blocks - 1)]) != 0;
            spread(row, part, blocks, p.w, vx, 8);
        }
        // (For each colour of a pixel.)
        uint32_t* to = (uint32_t*)hidden[i];
        for (int x = 0; x < p.w; x++) to[x] = (uint32_t)vx[x] * 0x01010101u;
    }
    const struct {
        const Between::Motion& motion;
        const uint32_t* from;
        int times;
        const uint8_t* wanted;
    } all[4] = {{p.to_left, p.left, p.time, nullptr},
                {p.to_right, p.right, 256 - p.time, nullptr},
                {p.before, p.left, p.time, some[1]},
                {p.after, p.right, 256 - p.time, some[0]}};
    for (int i = 0; i < 4; i++) {
        between(all[i].motion.x.data(), blocks, v, all[i].times, row);
        between(all[i].motion.y.data(), blocks, v, all[i].times, row + blocks);
        move(p, all[i].from, row, row + blocks, all[i].wanted, y, vx, vy, at, pixels[i]);
    }
}

// The middle one of nine, for each of n.
QUICK void middle(const int16_t* const from[9], int n, int unit, int16_t* __restrict to) {
    for (int i = 0; i < n; i++) {
        int16_t v[9];
        for (int j = 0; j < 9; j++) v[j] = from[j][i];
        const auto sort = [&](int a, int b) {
            const int16_t least = std::min(v[a], v[b]);
            v[b] = std::max(v[a], v[b]);
            v[a] = least;
        };
        sort(1, 2), sort(4, 5), sort(7, 8), sort(0, 1), sort(3, 4), sort(6, 7), sort(1, 2);
        sort(4, 5), sort(7, 8), sort(0, 3), sort(5, 8), sort(4, 7), sort(3, 6), sort(1, 4);
        sort(2, 5), sort(4, 7), sort(4, 2), sort(6, 4), sort(4, 2);
        to[i] = (int16_t)(v[4] * unit);
    }
}

// How much two blocks of 8 by 8 pixels differ.
INLINE int apart(const uint8_t* a, const uint8_t* b, int w) {
    int sum = 0;
    for (int y = 0; y < 8; y++)
        for (int x = 0; x < 8; x++) sum += abs(a[y * w + x] - b[y * w + x]);
    return sum;
}

}  // namespace

void Between::Motion::settle(int across, int down, int unit) {
    for (std::vector<int16_t>* all : {&x, &y}) {
        // (Each line with its ends once more.)
        const int wide = across + 2;
        std::vector<int16_t> was((size_t)wide * down);
        for (int j = 0; j < down; j++) {
            const int16_t* from = all->data() + (size_t)j * across;
            int16_t* to = was.data() + (size_t)j * wide;
            std::copy(from, from + across, to + 1);
            to[0] = from[0];
            to[wide - 1] = from[across - 1];
        }
        for (int j = 0; j < down; j++) {
            const int16_t* from[9];
            for (int i = 0; i < 9; i++)
                from[i] = was.data() + (size_t)std::clamp(j + i / 3 - 1, 0, down - 1) * wide + i % 3;
            middle(from, across, unit, all->data() + (size_t)j * across);
        }
    }
}

QUICK void Between::stay(const uint8_t* left, const uint8_t* right, int w, int h) {
    for (int y = 0; y < down; y++) {
        for (int x = 0; x < across; x++) {
            const int i = y * across + x;
            int16_t *ax = &to_left.x[i], *ay = &to_left.y[i], *bx = &to_right.x[i],
                    *by = &to_right.y[i];
            if (!(*ax | *ay | *bx | *by)) continue;
            // (Halfway, whatever the time: so that it is the same for all between the two.)
            const auto at = [&](int vx, int vy) {
                const int px = std::clamp(STEP / 2 * x + ((vx + 4) >> 3), 0, w - 8);
                const int py = std::clamp(STEP / 2 * y + ((vy + 4) >> 3), 0, h - 8);
                return (size_t)py * w + px;
            };
            const int moved = apart(left + at(*ax, *ay), right + at(*bx, *by), w);
            // (Nothing to gain.)
            if (moved < 3 * 64) continue;
            const size_t here = at(0, 0);
            if (apart(left + here, right + here, w) * 10 < moved * 11) *ax = *ay = *bx = *by = 0;
        }
    }
}

QUICK void dim(const uint32_t* from, int w, int h, uint8_t* to) {
    const int across = w / 2;
    for (int y = 0; y < h / 2; y++, to += across) {
        const uint32_t *a = from + (size_t)2 * y * w, *b = a + w;
        for (int x = 0; x < across; x++) {
            // (Red and blue in one number, for the four pixels at once.)
            const uint32_t p[4] = {a[2 * x], a[2 * x + 1], b[2 * x], b[2 * x + 1]};
            uint32_t sides = 0, green = 0;
            for (uint32_t i : p) {
                sides += i & 0xff00ffu;
                green += (i >> 8) & 0xffu;
            }
            to[x] = (uint8_t)(((sides & 0xffffu) + (sides >> 16) + 2 * green + 8) >> 4);
        }
    }
}

void Between::draw(uint32_t* out) const {
    const size_t n = w;
    std::vector<int32_t> numbers(2 * across + n * 4);
    std::vector<uint8_t> wanted(2 * (across + 1));
    std::vector<uint32_t> lines(n * 6);
    int32_t *row = numbers.data(), *vx = row + 2 * across, *vy = vx + n, *at = vy + n;
    uint32_t* const pixels[4] = {&lines[0], &lines[n], &lines[2 * n], &lines[3 * n]};
    uint8_t* const hidden[2] = {(uint8_t*)&lines[4 * n], (uint8_t*)&lines[5 * n]};
    for (int y = 0; y < h; y++) {
        line(*this, y, row, vx, vy, at, wanted.data(), pixels, hidden);
        combine(w * 4, time, (const uint8_t*)pixels[0], (const uint8_t*)pixels[1],
                (const uint8_t*)pixels[2], (const uint8_t*)pixels[3], hidden[0], hidden[1],
                (uint8_t*)(out + (size_t)y * w));
    }
}
