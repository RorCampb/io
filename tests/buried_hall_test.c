// Exercise the actual traversal motor, camera and published lighting without a window.
#define _POSIX_C_SOURCE 200809L
#include "../include/io.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static IoVec3 move(IoApp *app, float right, float forward, int ticks) {
    IoItemState hero;
    for (int i = 0; i < ticks; ++i) {
        assert(io_app_game_action(app, 2, 0, right, forward));
        io_app_update(app, 1.f / 60.f);
        assert(io_app_item_state(app, 1, &hero));
        assert(hero.anchor.z >= 75.99f && hero.anchor.z <= 96.01f);
    }
    return hero.anchor;
}

static float lateral(IoVec3 p) { return (p.x-p.y)/sqrtf(2); }
static float along(IoVec3 p) { return (p.x+p.y-320)/sqrtf(2); }

static void check_lighting(IoApp *app, bool inside) {
    const float daylight[] = {.21f, .24f, .28f};
    IoFrame frame;
    assert(io_app_frame(app, 1, &frame));
    for (int i = 0; i < 3; ++i)
        assert(fabsf(frame.ambient_light[i] - daylight[i]) < .00001f);
    int boxes = 0;
    bool warm = false;
    for (size_t i = 0; i < frame.light_count; ++i) {
        const IoLight *light = &frame.lights[i];
        float type = light->direction_type[3];
        warm |= type == 1 && light->color_intensity[0] > light->color_intensity[2];
        if (type == 2) assert(light->color_intensity[0] > light->color_intensity[2]);
        if (type != 3) continue;
        ++boxes;
        for (int c = 0; c < 3; ++c)
            assert(light->color_intensity[c] == 0.f);
        assert(light->color_intensity[3] > 0.f);
    }
    assert(frame.shadow_light_index >= 0 && frame.shadow_instance_count > 0);
    if (inside) assert(boxes && warm);
    else assert(boxes == 3); // All entrance volumes coexist with daylight.
}

static float spell(IoApp *app, IoVec3 p, bool full) {
    IoFrame frame;
    assert(io_app_frame(app, 1, &frame));
    assert(frame.light_count);
    const IoLight *light = &frame.lights[frame.light_count-1];
    if (light->direction_type[3] != 1 || !light->cone[3]) {
        assert(!full);
        return 0;
    }
    const float *orb = light->position_range;
    assert(hypotf(orb[0]-p.x,orb[1]-p.y) < 1.f);
    if (full) {
        assert(light->cone[3] == 1 && light->color_intensity[3] > 1);
        assert(orb[2]-p.z > .55f && orb[2]-p.z < 1.8f);
        assert(frame.joint_count == 65 && frame.shadow_joint_count == 65);
        for (size_t i = 0; i < 16*frame.joint_count; ++i)
            assert(fabsf(frame.joint_matrices[i]-frame.shadow_joint_matrices[i]) < .0001f);
    }
    return light->cone[3];
}

static void check_sword(IoApp *app) {
    IoGameView hud;
    IoFrame frame;
    assert(io_app_game_view(app,&hud) && hud.pointer_aim && hud.aim_crosshair);
    assert(strstr(hud.lines[0],"LIGHT SPELL [ON]"));
    assert(io_app_game_action(app,15,1,.12f,0)); // Pointer aim
    move(app,0,0,12);
    assert(io_app_game_action(app,5,0,0,0)); // Blade trace
    assert(io_app_game_action(app,14,1,0,0));
    IoVec3 hero = move(app,0,0,12);
    spell(app,hero,true);
    assert(io_app_frame(app,1,&frame) && frame.grid_vertex_count >= 4);
    const float *orb = frame.lights[frame.light_count-1].position_range;
    // The offered palm is on the opposite side from the right-hand solver.
    assert(lateral((IoVec3){orb[0],orb[1],orb[2]}) > lateral(hero));
    IoVec3 first = frame.grid[1], last = frame.grid[frame.grid_vertex_count-1];
    assert(hypotf(hypotf(first.x-last.x,first.y-last.y),first.z-last.z) > .05f);
    assert(io_app_game_action(app,14,0,0,0));
    assert(io_app_game_action(app,5,0,0,0));
    assert(io_app_game_action(app,15,0,0,0));
    assert(io_app_game_action(app,6,0,0,0)); // Restore free orbit
    spell(app,move(app,0,0,45),true);
    assert(io_app_game_view(app,&hud) && !hud.pointer_aim && !hud.aim_crosshair);
    assert(io_app_game_action(app,6,0,0,0));
    move(app,0,0,45);
    assert(io_app_game_view(app,&hud) && hud.pointer_aim);
}

int main(void) {
    assert(setenv("IO_SCENE", "assets/dungeon/buried-hall.json", 1) == 0);
    IoApp *app = io_app_new();
    assert(app);
    IoVec3 start = move(app,0,0,1);
    assert(fabsf(start.z - 96.f) < .001f);
    check_lighting(app, false);
    assert(!spell(app,start,false));
    IoVec3 slope = move(app,0,1,480);
    assert(slope.z > 91.f && slope.z < 93.f);
    check_lighting(app, false);
    IoVec3 hall = move(app,0,1,1267);
    assert(fabsf(hall.z-76) < .001f && fabsf(along(hall)+84) < .1f);
    check_lighting(app, true);
    assert(io_app_game_action(app,13,0,0,0));
    float rising = spell(app,move(app,0,0,8),false);
    assert(rising > 0 && rising < 1);
    spell(app,move(app,0,0,24),true);
    check_sword(app);
    assert(io_app_game_action(app,12,1,0,0));
    spell(app,move(app,0,0,45),true);
    assert(io_app_game_action(app,12,0,0,0));
    move(app,0,0,45);
    for (int row=0; row<3; ++row) {
        if (row) move(app,0,1,353);
        for (int side=-1;side<=1;side+=2) {
            IoVec3 bridge = move(app,side,0,265);
            assert(fabsf(lateral(bridge)-side*15) < .25f);
            spell(app,bridge,true);
            IoVec3 crypt = move(app,side,0,318);
            assert(fabsf(lateral(crypt)-side*33) < .25f && fabsf(crypt.z-76) < .001f);
            assert(fabsf(along(crypt)+84+20*row) < .25f);
            IoVec3 aisle = move(app,-side,0,583);
            assert(fabsf(lateral(aisle)) < .25f);
        }
    }
    assert(io_app_game_action(app,13,0,0,0));
    assert(!spell(app,move(app,0,0,25),false));
    IoVec3 shrine = move(app,0,1,560);
    assert(along(shrine) < -149.9f && along(shrine) > -150.3f);
    IoVec3 back = move(app,0,-1,2915);
    assert(fabsf(back.z-start.z) < .001f && fabsf(along(back)-along(start)) < 1.f);
    check_lighting(app, false);
    io_app_free(app);

    // A sideways jump on the narrow bridge must not strand the player below.
    app = io_app_new();
    assert(app);
    move(app,0,1,1747);
    move(app,1,0,265);
    assert(io_app_game_action(app,4,0,0,0));
    IoVec3 rim = move(app,0,1,75);
    assert(along(rim) < -84.5f && along(rim) > -85.5f && fabsf(rim.z-76) < .001f);
    io_app_free(app);
    puts("PASS: descent, sword swing, palm light, camera, crouch, six bridges, shrine, return and edge collision");
}
