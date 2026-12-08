#ifndef IO_BENCHMARK_H
#define IO_BENCHMARK_H
#include <SDL2/SDL.h>
#include "renderer.h"

typedef struct BenchmarkOptions {
    const char *output;
    unsigned int frames, warmup;
    bool orbit, watch, hud, scene_distance, realtime, vsync;
    float view_yaw_degrees, view_pitch_degrees;
    bool view_target_set;
    IoVec3 view_target;
    bool walkthrough;
    uint64_t walkthrough_actor;
} BenchmarkOptions;

// Exit status: 0 success, 1 failure, 130 cancelled by the viewer.
int benchmark_run(SDL_Window *window, Renderer *renderer, IoApp *app,
                  const BenchmarkOptions *options);
#endif
