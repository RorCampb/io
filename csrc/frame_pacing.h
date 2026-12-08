#ifndef IO_FRAME_PACING_H
#define IO_FRAME_PACING_H
#include <stdint.h>
#include <time.h>
#include <SDL2/SDL_timer.h>

typedef struct {
    uint64_t next;
    unsigned fps;
} FrameClock;

// Anchor to the previous deadline to absorb small wake-up errors. After a
// missed frame, start a fresh interval instead of submitting catch-up frames.
static inline uint64_t frame_deadline(FrameClock *clock, uint64_t now,
                                      uint64_t frequency, unsigned fps) {
    uint64_t step = fps ? (frequency + fps / 2) / fps : 0;
    if (!fps || clock->fps != fps || (now > clock->next && now - clock->next > step / 4))
        clock->next = now;
    clock->fps = fps;
    uint64_t due = clock->next;
    clock->next += step;
    return due;
}

static inline void wait_for_frame_time(FrameClock *clock, unsigned fps) {
    if (!fps && !clock->fps) return;
    uint64_t freq = SDL_GetPerformanceFrequency();
    uint64_t now = SDL_GetPerformanceCounter();
    uint64_t due = frame_deadline(clock, now, freq, fps);
    if (due > now) {
        // All supported caps have intervals below one second. Let the CPU sleep
        // through the whole remaining interval, including its fractional ms.
        long ns = (long)((double)(due-now) * 1e9 / (double)freq);
        struct timespec remaining = {0, ns};
        nanosleep(&remaining, NULL);
    }
}
#endif
