// Exercise live, projected speech through the same Rust/C boundary as the HUD.
#define _POSIX_C_SOURCE 200809L
#include "../include/io.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(void) {
    assert(setenv("IO_SCENE", "assets/dungeon/village-life.json", 1) == 0);
    IoApp *app = io_app_new();
    assert(app && io_app_set_viewport(app, 1, 1440, 900));
    assert(io_app_tick_hz(app) == 144);
    IoGameView view;
    bool heard = false;
    for (int tick = 1; tick <= 480; ++tick) {
        io_app_update(app, 1.f/60.f);
        if (tick % 60) continue;
        assert(io_app_game_view(app, &view));
        IoControlState controls = io_app_control_state(app);
        assert(controls.enabled == view.enabled && controls.free_movement == view.free_movement
               && controls.pointer_aim == view.pointer_aim);
        assert(view.enabled && view.line_count == 0);
        assert(view.caption_count <= 8);
        for (unsigned i = 0; i < view.caption_count; ++i) {
            const IoWorldCaption *c = &view.captions[i];
            assert(c->speaking && c->title[0] && c->text[0]);
            assert(c->x >= 0 && c->x <= 1440 && c->y >= 0 && c->y <= 900);
            if (c->speaking && c->y > 140 && c->y < 865 && c->x > 130 && c->x < 1150) {
                heard = true;
                printf("%ds %s (%.0f, %.0f) %s\n", tick / 60, c->title, c->x, c->y, c->text);
            }
        }
    }
    assert(heard);
    for (unsigned i = 0; i < 6; ++i) {
        assert(io_app_game_action(app, 5, 0, 0, 0));
        for (int tick = 0; tick < 3; ++tick) io_app_update(app, 1.f/60.f);
        assert(io_app_game_view(app, &view) && view.enabled && view.line_count == 0);
    }
    io_app_free(app);
    puts("PASS: residents in earshot publish speech over their characters");
}
