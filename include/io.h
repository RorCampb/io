#ifndef IO_H
#define IO_H
#include <stddef.h>
#include <stdint.h>

/* Keep the Rust shadow projection's texel snapping in sync with this size. */
#define IO_DIRECTIONAL_SHADOW_MAP_SIZE 2048

typedef struct IoEditorView {
    uint32_t enabled,playing,dirty,preview,selected,count,trajectory,envelope,portal;
    char names[8][64];float values[16];char status[160],path[256];
} IoEditorView;
#include <stdbool.h>

typedef struct IoApp IoApp;
typedef struct IoWorkbenchView {
    uint32_t enabled,category,selected,count,dirty,preview,port,field_count;
    char names[8][64],labels[16][32];float values[16];
    char selected_name[64],status[160],path[256];
} IoWorkbenchView;
bool io_app_workbench_enable(IoApp *app,uint16_t port);
bool io_app_workbench_poll(IoApp *app);
bool io_app_workbench_view(const IoApp *app,IoWorkbenchView *out);
bool io_app_workbench_mode(IoApp *app,uint32_t category);
bool io_app_workbench_select(IoApp *app,uint32_t index);
bool io_app_workbench_edit(IoApp *app,uint32_t field,float value);
bool io_app_workbench_action(IoApp *app,uint32_t action);
bool io_app_editor_enable(IoApp *app);
bool io_app_editor_command(IoApp *app,uint32_t kind,uint32_t index,uint32_t field,float value);
bool io_app_editor_view(const IoApp *app,IoEditorView *out);
enum {IO_EDIT_SELECT=1,IO_EDIT_SET,IO_EDIT_COMMIT,IO_EDIT_UNDO,IO_EDIT_REDO,
      IO_EDIT_SAVE,IO_EDIT_PREVIEW,IO_EDIT_FRAME,IO_EDIT_PLAY,IO_EDIT_CAPTURE,IO_EDIT_DUPLICATE,IO_EDIT_TRAJECTORY,IO_EDIT_ADD_PORTAL};
typedef uint64_t IoCameraId;
typedef enum IoActionKind {
    IO_ACTION_ORBIT=1, IO_ACTION_ZOOM=2, IO_ACTION_RESET_VIEW=3,
    IO_ACTION_RESIZE_A=4, IO_ACTION_RESIZE_B=5, IO_ACTION_RESIZE_C=6,
    IO_ACTION_NEW_CAMERA=7, IO_ACTION_NEXT_CAMERA=8, IO_ACTION_PAN=9,
    IO_ACTION_DISTANCE=10, IO_ACTION_FOLLOW=11, IO_ACTION_GRID=12
} IoActionKind;
typedef struct IoAction {uint32_t kind; float x,y; int32_t delta;} IoAction;
typedef struct IoVec3 {float x,y,z;} IoVec3;
typedef struct IoVertex {
    IoVec3 position,normal;
    float color[4],emission[3];
    uint32_t joints[4];
    float weights[4];
    float uv[2]; /* glTF TEXCOORD_0; zero when absent. */
} IoVertex;
typedef struct IoInstance {
    uint64_t item_id;
    uint32_t model_id; // Concrete mesh selected by Rust for this camera.
    float transform[16];
    float color[3];
    uint32_t joint_offset;
    uint64_t version; /* Revision of this camera's render record. */
} IoInstance;
typedef struct IoRenderProposal {
    uint64_t item_id,version;
    uint32_t model_id;
} IoRenderProposal;
/* Four RGBA32F texels: direction_type.w is 0 directional, 1 point, 2 spot, 3 ambient box.
   A final point light with positive cone.w also emits a soft palm glow of that strength.
   For boxes, position_range stores center and bounding radius, direction_type.xyz
   and cone.w store inverse rotation, cone.xyz half extents, color_intensity.w fade. */
typedef struct IoLight {
    float position_range[4],direction_type[4],color_intensity[4],cone[4];
} IoLight;
typedef struct IoInstancePatch {
    size_t first, count;
} IoInstancePatch;
/* The complete arrays remain available. Apply these ranges only to the given
   world and base serial. A zero base or a missed frame requires a full upload. */
typedef struct IoInstanceUpdates {
    uint64_t world, base_serial;
    IoInstancePatch main, shadow;
} IoInstanceUpdates;
typedef struct IoFrame {
    const IoInstance *instances;
    size_t instance_count;
    const IoVec3 *grid;
    size_t grid_vertex_count;
    float clip_from_world[16];
    uint64_t serial,world_items,candidates,active_simulations;
    IoVec3 target;
    float render_distance;
    const float *joint_matrices;
    size_t joint_count;
    size_t guide_ends[3];
    const uint32_t *texture_demand;
    size_t texture_demand_count;
    uint64_t ledger_source; /* World identity; zero disables incremental rendering. */
    const IoRenderProposal *proposals; /* One per instance; same model-grouped order. */
    const IoLight *lights;
    size_t light_count;
    const uint32_t *light_tiles;
    size_t light_tile_words;
    uint32_t light_tile_columns,light_tile_rows;
    float light_viewport[2];
    const float *grass_grid; /* RGBA32F headers and moving-item influences. */
    size_t grass_grid_count;
    float grass_grid_mapping[4]; /* world origin x/y, cell size, side length */
    float ambient_light[3];
    float lighting_view_target[3],lighting_view_forward_convergence[4];
    const IoInstance *shadow_instances;
    size_t shadow_instance_count;
    const float *shadow_joint_matrices;
    size_t shadow_joint_count;
    float shadow_clip_from_world[16];
    int32_t shadow_light_index; /* -1 when no directional shadow is requested. */
    IoInstanceUpdates instance_updates;
} IoFrame;
typedef struct IoModel {
    const IoVertex *vertices;
    size_t vertex_count;
    const uint32_t *indices;
    size_t index_count;
    uint32_t topology;
    const struct IoMaterialPart *parts;
    size_t part_count;
    uint32_t vegetation;
} IoModel;
/* Texture IDs are shared across models; zero denotes no texture. */
typedef struct IoMaterialPart {
    uint32_t first_index,index_count,base_texture,normal_texture,metallic_roughness_texture;
    float normal_scale,metallic,roughness;
} IoMaterialPart;
typedef struct IoTexture {
    const uint8_t *rgba;
    size_t byte_count;
    uint32_t width,height,wrap_s,wrap_t,min_filter,mag_filter,srgb;
} IoTexture;
typedef struct IoItemState {
    uint64_t id;
    IoVec3 anchor,size;
    uint32_t health; // Current durability, or zero if the component is absent.
    uint64_t simulated_ticks;
} IoItemState;
typedef struct IoWorkerStats {
    uint64_t tick,overruns;
    double simulation_ms,snapshot_ms,snapshot_age_ms;
    uint32_t status; // 1 running, 2 stopped, 3 physics failure, 4 worker panic.
} IoWorkerStats;
typedef struct IoDamageText { float x,y,alpha;uint32_t amount; } IoDamageText;
typedef struct IoProjectileView { IoVec3 position;float radius; } IoProjectileView;
/* Read-only, screen-projected object gauges. Coordinates are logical window pixels. */
typedef struct IoWorldMeter { float x,y,value,width,color[3];char label[24]; } IoWorldMeter;
typedef struct IoWorldCaption {
    float x,y;
    uint32_t speaking;
    char title[32],text[48];
} IoWorldCaption;
/* Input routing needs just these flags, without building projected HUD data. */
typedef struct IoControlState { uint32_t enabled,free_movement,pointer_aim; } IoControlState;
IoControlState io_app_control_state(const IoApp *app);
typedef struct IoGameView {
    uint64_t selected_item;
    uint32_t enabled,free_movement,line_count,damage_count;
    char lines[12][64];
    IoDamageText damage[16];
    uint32_t projectile_count,aim_crosshair;
    float aim_x,aim_y;
    IoProjectileView projectiles[4];
    uint32_t meter_count,pointer_aim;
    IoWorldMeter meters[1024];
    uint32_t caption_count;
    IoWorldCaption captions[8];
} IoGameView;
typedef struct IoGameAction { uint32_t kind,slot; float x,y; } IoGameAction;
/* Owned UI copy; no borrowed strings. Null clears output and returns false. */
bool io_app_game_view(const IoApp *app,IoGameView *out);
/* 1 start, 2 screen move(x,y), 3 select ability(slot), 4 pass, 5 target, 6 player,
   7 click target(logical x,y), 8 orbit, 9 talk, 10 recruit, 11 map toggle.
   Traversal mode: 4 jump, 12 held crouch (slot=0/1), 13 palm light if enabled or room camera.
   Weapon playground: 14 held left-button attack, 16 held right-button rotation
   (slot=0/1), 5 blade trace toggle.
   15 normalized pointer aim (x,y in [-1,1], right/down positive; slot=0 clears).
   Selection does not execute attacks. Exploration actions require that plugin.
   Worker mode returns queue acceptance; rules are validated on the worker. */
bool io_app_game_action(IoApp *app,uint32_t kind,uint32_t slot,float x,float y);

/* Runtime playground tuning. FOV is full width, with smooth falloff to its edge.
   Settings read the latest publication; setters return queue acceptance in worker mode. */
typedef struct IoAttentionSettings {
    uint64_t observer,target;
    float fov_degrees,notice_attention;
    uint32_t has_pursuit;
} IoAttentionSettings;
bool io_app_attention_settings(const IoApp *app,uint32_t index,IoAttentionSettings *out);
bool io_app_tune_attention(IoApp *app,uint64_t observer,uint64_t target,float fov_degrees,float notice_attention);

// Handles belong to Rust. Use on one thread; free once. Null handles are accepted.
IoApp *io_app_new(void);
// Real-time simulation worker; the handle and all OpenGL calls stay on the caller thread.
IoApp *io_app_new_realtime(void);
/* Configured target simulation rate; null returns zero. Not measured throughput. */
uint32_t io_app_tick_hz(const IoApp *app);
// Last consumed publication, not a synchronous read of the live worker world.
bool io_app_worker_stats(const IoApp *app,IoWorkerStats *out);
void io_app_free(IoApp *app);
bool io_app_dispatch(IoApp *app,IoAction action);
// Resolve a UTF-8 state name within the item's appearance. Returns true only
// when changed in synchronous mode; in worker mode, true means queued, not applied.
// Invalid item/state/null arguments are rejected. A full worker queue returns false.
// name must be NUL-terminated; consume borrowed frames before calling.
bool io_app_set_visual_state(IoApp *app,uint64_t item_id,const char *name);
IoCameraId io_app_active_camera(const IoApp *app);
// Clone the active camera without selecting it. ID 0 means failure.
IoCameraId io_app_create_camera(IoApp *app);
bool io_app_select_camera(IoApp *app,IoCameraId camera);
bool io_app_set_viewport(IoApp *app,IoCameraId camera,int32_t width,int32_t height);
bool io_app_set_camera_target(IoApp *app,IoCameraId camera,IoVec3 target);
// World-unit radius around the orthographic camera target, clamped to [8,20000].
bool io_app_set_render_distance(IoApp *app,IoCameraId camera,float distance);
void io_app_update(IoApp *app,float seconds);
// In worker mode update polls publications; seconds does not drive the worker clock.
// Column-major matrices. Arrays are borrowed until the next mutable app call or free.
// Invalid handles/IDs clear the output and return false. Never free borrowed arrays.
bool io_app_frame(IoApp *app,IoCameraId camera,IoFrame *out);
// Indexed models; returned arrays are immutable and valid for the process lifetime.
bool io_model_get(uint32_t model_id,IoModel *out);
/* Borrowed immutable pixel data valid for the process lifetime. */
bool io_texture_get(uint32_t texture_id,IoTexture *out);
// Read state whether or not an item is visible. Output is an owned value copy.
bool io_app_item_state(const IoApp *app,uint64_t item_id,IoItemState *out);
#endif
