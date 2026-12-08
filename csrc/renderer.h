#ifndef IO_RENDERER_H
#define IO_RENDERER_H
#include <stdbool.h>
#include <stddef.h>
#include "io.h"
#include "dynamic_buffer.h"
#include "render_ledger.h"
#include "hud.h"

typedef struct RenderModel {
    uint32_t id;
    unsigned int vao,vbo,ebo;
    int index_count;
    unsigned int topology;
    const IoMaterialPart *parts;
    size_t part_count;
    bool vegetation;
} RenderModel;
typedef struct RenderTexture {
    uint32_t id;
    unsigned int texture;
    size_t bytes;
    double last_needed;
} RenderTexture;
typedef struct Renderer {
    Hud hud;
    unsigned int program,solid_program,grid_vao,joint_texture,light_texture,light_tile_texture,grass_texture,white_texture;
    unsigned int shadow_program,shadow_fbo,shadow_texture,shadow_joint_texture;
    DynamicBuffer instances,grid,joints,lights,light_tiles,grass_grid,shadow_instances,shadow_joints;
    RenderLedger ledger;
    int max_joint_matrices,max_lights;
    int matrix_uniform,viewport_uniform,width_uniform;
    int solid_matrix_uniform,joints_uniform;
    int lights_uniform,light_count_uniform,ambient_uniform;
    int light_tile_sampler_uniform,light_tile_size_uniform,light_viewport_uniform;
    int lighting_target_uniform,lighting_forward_uniform;
    int vegetation_uniform,grass_grid_uniform,grass_mapping_uniform,wind_uniform;
    int shadow_matrix_uniform,shadow_sampler_uniform,shadow_index_uniform;
    int depth_matrix_uniform,depth_joints_uniform;
    bool shadow_valid;
    int ledger_uniform,ledger_mode_uniform;
    int base_sampler,normal_sampler,mr_sampler,has_base,has_normal,has_mr,normal_scale,roughness,metallic;
    int outline_offset_uniform,outline_mode_uniform,stencil_bits;
    unsigned int effect_program,effect_vao,effect_vbo;
    int effect_matrix_uniform,effect_scale_uniform,effect_glow_uniform;
    int width,height,drawable_width,drawable_height;
    float pixel_scale;
    RenderModel *models;
    size_t model_count;
    RenderTexture *textures;
    size_t texture_count,texture_bytes,texture_budget,texture_cursor;
    double texture_now;
    uint64_t texture_uploads,texture_evictions;
    uint64_t frame_serial,frame_source,frame_world;
    bool frame_uploaded;
    size_t last_upload_bytes;
    size_t last_instance_upload_bytes,last_joint_upload_bytes,last_grid_upload_bytes;
    size_t last_light_upload_bytes,last_shadow_upload_bytes;
    uint64_t last_model_draw_calls,last_submitted_triangles;
    uint64_t last_shadow_draw_calls,last_shadow_triangles;
} Renderer;
bool renderer_init(Renderer *renderer);
void renderer_destroy(Renderer *renderer);
bool renderer_resize(Renderer *renderer,int width,int height,int drawable_width,int drawable_height);
bool renderer_draw(Renderer *renderer,const IoFrame *frame);
bool renderer_draw_hud(Renderer *renderer);
bool renderer_draw_guides(Renderer *renderer,const IoFrame *frame);
#endif
