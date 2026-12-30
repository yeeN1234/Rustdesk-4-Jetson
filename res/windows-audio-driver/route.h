// SPDX-License-Identifier: MS-PL
// 48 kHz / 16-bit / stereo, one producer and one consumer per virtual cable.
// The PortCls adapter owns the memory. No global FIFO, file, or user mapping.
#pragma once
#if !defined(_KERNEL_MODE)
#include <cstring>
#endif

namespace rd_audio {
class PcmRoute final {
public:
    static constexpr unsigned Frame = 4;
    static constexpr unsigned BytesPerMs = 48 * Frame;
    static constexpr unsigned Capacity = 20 * BytesPerMs;
    static constexpr unsigned MaximumDma = 200 * BytesPerMs;

    void Reset() noexcept {
        Erase(data, Capacity);
        head = size = 0;
    }

    void Initialize() noexcept {
        sending = receiving = blocked = false;
        Reset();
    }

    void Running(bool capture, bool active) noexcept {
        bool& state = capture ? receiving : sending;
        if (state != active) {
            state = active;
            Reset();
        }
    }

    void Protected(bool preventCopy) noexcept {
        if (blocked != preventCopy) {
            blocked = preventCopy;
            Reset();
        }
    }

    void Render(const unsigned char* src, unsigned bytes) noexcept {
        if (!(sending && receiving) || blocked || !bytes) return;
        if (!src || (bytes % Frame)) {
            Reset();
            return;
        }
        if (bytes >= Capacity) {
            src += bytes - Capacity;
            head = size = 0;
            bytes = Capacity;
        }
        // A stalled consumer discards the oldest complete frames.
        unsigned freeBytes = Capacity - size;
        if (bytes > freeBytes) {
            unsigned discard = bytes - freeBytes;
            head = (head + discard) % Capacity;
            size -= discard;
        }
        const unsigned tail = (head + size) % Capacity;
        const unsigned first = Smaller(bytes, Capacity - tail);
        Copy(data + tail, src, first);
        Copy(data, src + first, bytes - first);
        size += bytes;
    }

    void Capture(unsigned char* dst, unsigned bytes) noexcept {
        if (!dst || !bytes) return;
        if (!(sending && receiving) || blocked || bytes % Frame) {
            Erase(dst, bytes);
            return;
        }
        unsigned count = Smaller(bytes, size);
        const unsigned first = Smaller(count, Capacity - head);
        Copy(dst, data + head, first);
        Copy(dst + first, data, count - first);
        // Never replay samples on an underrun. Clear consumed data as well.
        Erase(data + head, first);
        Erase(data, count - first);
        Erase(dst + count, bytes - count);
        head = (head + count) % Capacity;
        size -= count;
    }

    // A DMA cursor can cross the end at most once. A longer interval means
    // the previous contents are stale and must not be recirculated.
    void Transfer(bool capture, unsigned char* dma, unsigned capacity,
                  unsigned offset, unsigned bytes) noexcept {
        if (!dma || !bytes || !capacity || capacity > MaximumDma || offset >= capacity)
            return;
        if (bytes > capacity || (bytes | capacity | offset) % Frame != 0) {
            Reset();
            if (capture) Erase(dma, capacity);
            return;
        }
        const unsigned first = Smaller(bytes, capacity - offset);
        if (capture) {
            Capture(dma + offset, first);
            Capture(dma, bytes - first);
        } else {
            Render(dma + offset, first);
            Render(dma, bytes - first);
        }
    }

private:
    static unsigned Smaller(unsigned a, unsigned b) noexcept { return a < b ? a : b; }
    static void Copy(unsigned char* dst, const unsigned char* src, unsigned n) noexcept {
        if (!n) return;
#if defined(_KERNEL_MODE)
        RtlCopyMemory(dst, src, n);
#else
        std::memcpy(dst, src, n);
#endif
    }
    static void Erase(unsigned char* dst, unsigned n) noexcept {
        if (!n) return;
#if defined(_KERNEL_MODE)
        RtlSecureZeroMemory(dst, n);
#else
        std::memset(dst, 0, n);
#endif
    }
    unsigned char data[Capacity];
    unsigned head, size;
    bool sending, receiving, blocked;
};

#if defined(_KERNEL_MODE)
// DPCs acquire the stream's position lock first, then this per-pair lock.
// No path acquires the position lock while holding the route lock.
class Route final {
    KSPIN_LOCK lock;
    PcmRoute pipe;
public:
    void Initialize() {
        KeInitializeSpinLock(&lock);
        pipe.Initialize();
    }

    void Running(bool capture, bool active) {
        KIRQL old;
        KeAcquireSpinLock(&lock, &old);
        pipe.Running(capture, active);
        KeReleaseSpinLock(&lock, old);
    }

    void Protected(bool value) {
        KIRQL old;
        KeAcquireSpinLock(&lock, &old);
        pipe.Protected(value);
        KeReleaseSpinLock(&lock, old);
    }

    void Transfer(bool capture, BYTE* dma, ULONG capacity, ULONG offset, ULONG bytes) {
        KIRQL old;
        KeAcquireSpinLock(&lock, &old);
        pipe.Transfer(capture, dma, capacity, offset, bytes);
        KeReleaseSpinLock(&lock, old);
    }

    void Destroy() {
        // Called after PortCls has released the last reference.
        RtlSecureZeroMemory(&pipe, sizeof(pipe));
    }
};
#endif
} // namespace rd_audio
