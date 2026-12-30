// SPDX-License-Identifier: MS-PL
// Offline reference tests for the exact PCM implementation in the driver.
#include "route.h"
#include <algorithm>
#include <array>
#include <cstdio>
#include <cstdlib>
#include <deque>
#include <random>
#include <vector>

using rd_audio::PcmRoute;
using Bytes = std::vector<unsigned char>;
static void check(bool value, int line) {
    if (!value) {
        std::fprintf(stderr, "Failed at line %d\n", line);
        std::exit(1);
    }
}
#define CHECK(x) check((x), __LINE__)

static Bytes read(PcmRoute& r, unsigned count) {
    Bytes dst(count, 0xa5);
    r.Capture(dst.data(), count);
    return dst;
}

static void pair_test() {
    PcmRoute a{}, b{};
    Bytes mic(960, 0x13), mix(960, 0x62), zero(960);
    for (auto route : {&a, &b}) {
        route->Initialize();
        route->Running(false, true);
        route->Render(mic.data(), 960); // No listener. Never retain these frames.
        route->Running(true, true);
        CHECK(read(*route, 960) == zero);
    }
    for (int i = 0; i < 8; ++i) {
        a.Render(mic.data(), 960);
        b.Render(mix.data(), 960);
        CHECK(read(b, 960) == mix);
        CHECK(read(a, 960) == mic);
        CHECK(read(a, 960) == zero);
    }
    a.Render(mic.data(), 960);
    b.Render(mix.data(), 960);
    a.Protected(true);
    CHECK(read(a, 960) == zero);
    CHECK(read(b, 960) == mix);
    a.Render(mic.data(), 960);
    a.Protected(false);
    CHECK(read(a, 960) == zero);
    for (bool capture : {false, true}) {
        a.Render(mic.data(), 960);
        a.Running(capture, false);
        a.Render(mix.data(), 960);
        a.Running(capture, true);
        CHECK(read(a, 960) == zero);
    }
    a.Render(mic.data(), 960);
    a.Render(mic.data(), 3);
    CHECK(read(a, 960) == zero);
    a.Render(mix.data(), 960);
    CHECK(read(a, 3) == Bytes(3));
    CHECK(read(a, 960) == mix);
}

static void dma_test() {
    PcmRoute p{};
    p.Initialize();
    p.Running(false, true);
    p.Running(true, true);
    constexpr unsigned n = 1920;
    Bytes sender(n), reader(n, 0xa5);
    for (unsigned i = 0; i < n; ++i)
        sender[i] = static_cast<unsigned char>(1 + i % 253);
    // Both DMA cursors wrap in different places. Neither can change the
    // bytes outside of its active range.
    p.Transfer(false, sender.data(), n, 1800, 960);
    p.Transfer(true, reader.data(), n, 1408, 960);
    for (unsigned i = 0; i < n; ++i)
        CHECK(reader[(1408+i)%n] == (i < 960 ? sender[(1800+i)%n] : 0xa5));
    p.Transfer(false, sender.data(), n, 0, 960);
    p.Transfer(true, reader.data(), n, 0, 2*n);
    CHECK(reader == Bytes(n));
    CHECK(read(p, 960) == Bytes(960));
    p.Transfer(false, sender.data(), n, 21, 960);
    CHECK(read(p, 960) == Bytes(960));
    p.Transfer(false, nullptr, n, 0, 960);
    p.Transfer(false, sender.data(), 0, 0, 0);
    p.Transfer(true, reader.data(), n, n+1, 4);
    CHECK(reader == Bytes(n));
}

// Five minutes of PCM in each direction of the two rate combinations.
// Different DMA ring sizes exercise both wrap points on every few callbacks.
static void steady_dma_test() {
    constexpr unsigned quantum = 5 * PcmRoute::BytesPerMs;
    for (unsigned producer : {1u, 2u}) {
        const unsigned consumer = 3 - producer;
        PcmRoute pipe{};
        pipe.Initialize();
        pipe.Running(false, true);
        pipe.Running(true, true);
        constexpr unsigned srcSize = quantum * 5;
        constexpr unsigned dstSize = quantum * 7;
        Bytes src(srcSize), dst(dstSize);
        unsigned written = 0, consumed = 0;
        // Use a distinct repeatable stereo test pattern on each pair.
        auto signal = [producer](unsigned byte) {
            return static_cast<unsigned char>((byte * 37 + byte / 509 + 61 * producer) % 251);
        };
        for (unsigned tick = 1; tick <= 60000; ++tick) {
            if (tick % producer == 0) {
                const unsigned bytes = producer * quantum;
                for (unsigned j = 0; j < bytes; ++j)
                    src[(written + j) % srcSize] = signal(written + j);
                pipe.Transfer(false, src.data(), srcSize, written % srcSize, bytes);
                written += bytes;
            }
            // Capture starts once one complete 10 ms block has arrived.
            if (tick >= 2 && (tick - 2) % consumer == 0) {
                const unsigned bytes = consumer * quantum;
                pipe.Transfer(true, dst.data(), dstSize, consumed % dstSize, bytes);
                for (unsigned j = 0; j < bytes; ++j)
                    CHECK(dst[(consumed + j) % dstSize] == signal(consumed + j));
                consumed += bytes;
            }
        }
        auto remaining = read(pipe, written - consumed);
        for (unsigned char value : remaining) CHECK(value == signal(consumed++));
        CHECK(written == consumed && read(pipe, quantum) == Bytes(quantum));
    }
}

static void randomized() {
    std::mt19937 gen(0x10293847);
    PcmRoute actual[2];
    std::deque<unsigned char> queues[2];
    bool up[2][2]{};
    bool blocked[2]{};
    for (auto& r : actual) r.Initialize();
    for (unsigned i = 0; i < 100000; ++i) {
        const unsigned id = gen() % 2;
        auto& route = actual[id];
        auto& q = queues[id];
        auto& states = up[id];
        const unsigned n = (gen() % 1600) * 4;
        const unsigned op = gen() % 50;
        if (op < 2) {
            states[op] = !states[op];
            route.Running(op == 1, states[op]);
            q.clear();
        } else if (op == 2) {
            blocked[id] = !blocked[id];
            route.Protected(blocked[id]);
            q.clear();
        } else if (op < 26) {
            Bytes input(n);
            for (auto& b : input) b = static_cast<unsigned char>(gen());
            route.Render(input.data(), n);
            if (states[0] && states[1] && !blocked[id]) {
                for (auto b : input) q.push_back(b);
                while (q.size() > PcmRoute::Capacity) q.pop_front();
            }
        } else {
            auto out = read(route, n);
            for (unsigned j = 0; j < n; ++j) {
                if (q.empty()) {
                    CHECK(out[j] == 0);
                } else {
                    CHECK(out[j] == q.front());
                    q.pop_front();
                }
            }
        }
    }
}

int main() {
    pair_test();
    dma_test();
    steady_dma_test();
    randomized();
    puts("PASS PCM pairs, stop, protection, DMA wrap, 5/10 ms for 2 x 300 s, 100000 reference operations");
}
