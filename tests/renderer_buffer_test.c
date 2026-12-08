#include <SDL2/SDL.h>
#include <OpenGL/gl3.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include "../csrc/renderer.h"
#include "../csrc/editor_ui.h"
#include "../csrc/attention_ui.h"

static void check_contents(const DynamicBuffer *b, const void *expected, size_t bytes) {
    void *actual=malloc(bytes);
    assert(actual);
    glBindBuffer(b->target,b->id);
    GLint64 size=0;
    glGetBufferParameteri64v(b->target,GL_BUFFER_SIZE,&size);
    assert((size_t)size==b->capacity && b->used==bytes);
    glGetBufferSubData(b->target,0,(GLsizeiptr)bytes,actual);
    assert(glGetError()==GL_NO_ERROR && memcmp(actual,expected,bytes)==0);
    free(actual);
}
static void check_ledger_contents(const Renderer *r,const IoFrame *frame) {
    for(size_t i=0;i<frame->instance_count;i++){
        size_t slot=r->ledger.draw_slots[i];LedgerRecord actual;
        assert(slot<r->ledger.count && r->ledger.entries[slot].id==frame->instances[i].item_id);
        glBindBuffer(GL_TEXTURE_BUFFER,r->ledger.records_gpu.id);
        glGetBufferSubData(GL_TEXTURE_BUFFER,slot*sizeof(actual),sizeof(actual),&actual);
        assert(glGetError()==GL_NO_ERROR);
        assert(memcmp(actual.matrix,frame->instances[i].transform,sizeof(actual.matrix))==0);
        assert(memcmp(actual.color,frame->instances[i].color,sizeof(frame->instances[i].color))==0);
        assert(actual.joint[0]==frame->instances[i].joint_offset);
    }
}

static void check_stream(unsigned int target) {
    DynamicBuffer b;
    unsigned char data[80];
    memset(data,0x5a,sizeof(data));
    assert(dynamic_buffer_init(&b,target,16,128));
    unsigned int id=b.id;
    assert(dynamic_buffer_upload(&b,NULL,0,1));
    assert(b.capacity==0 && b.orphanings==0);
    assert(dynamic_buffer_upload(&b,data,8,1));
    assert(b.capacity==16 && b.growths==1);
    check_contents(&b,data,8);
    assert(dynamic_buffer_upload(&b,data,sizeof(data),1));
    assert(b.capacity==128 && b.growths==2 && b.id==id);
    check_contents(&b,data,sizeof(data));
    data[0]=0x7c;
    assert(dynamic_buffer_upload(&b,data,4,1));
    check_contents(&b,data,4);
    assert(dynamic_buffer_upload(&b,NULL,0,1));
    assert(b.capacity==128 && b.used==0 && b.uploads==3);
    assert(!dynamic_buffer_upload(&b,NULL,1,1));
    assert(!dynamic_buffer_upload(&b,data,SIZE_MAX,16));
    assert(!dynamic_buffer_upload(&b,data,129,1));
    assert(!dynamic_buffer_upload(&b,data,1,0));
    assert(b.uploads==3 && b.growths==2 && glGetError()==GL_NO_ERROR);
    assert(dynamic_buffer_upload(&b,data,sizeof(data),1));
    check_contents(&b,data,sizeof(data));
    assert(b.uploaded_bytes==172 && b.peak_used==80 && b.orphanings==4);
    dynamic_buffer_destroy(&b);
    assert(b.id==0 && glIsBuffer(id)==GL_FALSE);
    dynamic_buffer_destroy(&b);
}

static bool has_texture(Renderer *r,uint32_t id){
    for(size_t i=0;i<r->texture_count;i++)if(r->textures[i].id==id)return true;
    return false;
}
static void check_grass(void) {
    IoApp *app=io_app_new();assert(app);Renderer r;assert(renderer_init(&r));
    assert(renderer_resize(&r,640,400,640,400));assert(io_app_set_viewport(app,1,640,400));
    IoFrame frame;assert(io_app_frame(app,1,&frame));assert(frame.grass_grid_count>=1024);
    const size_t bytes=640u*400u*4u;
    unsigned char *before=malloc(bytes),*after=malloc(bytes);assert(before && after);
    float *grid=calloc(1025u*4u,sizeof(float));assert(grid);
    for(size_t i=0;i<1024;i++)grid[i*4]=1024;
    frame.ledger_source=0;frame.grass_grid=grid;frame.grass_grid_count=1025;
    frame.grass_grid_mapping[0]=frame.grass_grid_mapping[1]=0;
    frame.grass_grid_mapping[2]=4;frame.grass_grid_mapping[3]=32;
    frame.serial++;assert(renderer_draw(&r,&frame));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,before);
    grid[1024*4]=80;grid[1024*4+1]=80;grid[1024*4+2]=0;grid[1024*4+3]=4;
    for(size_t i=0;i<1024;i++)grid[i*4+1]=1;
    frame.serial++;assert(renderer_draw(&r,&frame));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,after);
    size_t distant=0;for(size_t i=0;i<bytes;i+=4)if(abs(before[i]-after[i])+abs(before[i+1]-after[i+1])+abs(before[i+2]-after[i+2])>12)distant++;
    grid[1024*4]=20;grid[1024*4+1]=20;
    frame.serial++;assert(renderer_draw(&r,&frame));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,after);
    size_t changed=0;for(size_t i=0;i<bytes;i+=4)if(abs(before[i]-after[i])+abs(before[i+1]-after[i+1])+abs(before[i+2]-after[i+2])>12)changed++;
    assert(changed>100 && changed>distant+100);
    free(grid);free(before);free(after);renderer_destroy(&r);io_app_free(app);
    puts("PASS: nearby moving-object influence visibly bends shared grass");
}
static void check_lighting(void) {
    IoApp *app=io_app_new();assert(app);Renderer r;assert(renderer_init(&r));
    assert(renderer_resize(&r,640,400,640,400));assert(io_app_set_viewport(app,1,640,400));
    IoFrame frame;assert(io_app_frame(app,1,&frame));
    assert(frame.light_count==2 && frame.lights[0].direction_type[3]==0 && frame.lights[1].direction_type[3]==1);
    assert(frame.shadow_light_index==0 && frame.shadow_instance_count>frame.instance_count);
    const size_t bytes=640u*400u*4u;
    unsigned char *dark=malloc(bytes),*lit=malloc(bytes);assert(dark && lit);
    IoFrame before_shadow=frame;before_shadow.ledger_source=0;before_shadow.shadow_light_index=-1;
    assert(renderer_draw(&r,&before_shadow));
    IoFrame shadow=frame;shadow.ledger_source=0;shadow.light_count=1;shadow.light_tile_columns=0;
    shadow.serial++;
    assert(renderer_draw(&r,&shadow));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,dark);
    assert(r.last_shadow_draw_calls>0);
    assert(renderer_draw(&r,&shadow));assert(r.last_shadow_draw_calls==0);
    IoInstance *casters=malloc(frame.shadow_instance_count*sizeof(*casters));assert(casters);
    size_t caster_count=0;
    for(size_t i=0;i<frame.shadow_instance_count;i++)if(frame.shadow_instances[i].item_id!=3)casters[caster_count++]=frame.shadow_instances[i];
    assert(caster_count+1==frame.shadow_instance_count);
    IoFrame without=shadow;without.serial++;without.shadow_instances=casters;without.shadow_instance_count=caster_count;
    assert(renderer_draw(&r,&without));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,lit);
    assert(r.last_shadow_draw_calls>0);
    size_t offscreen_pixels=0;
    for(size_t i=0;i<bytes;i+=4)if(lit[i]>dark[i]+8)offscreen_pixels++;
    assert(offscreen_pixels>30);
    shadow.shadow_light_index=-1;shadow.serial++;
    assert(renderer_draw(&r,&shadow));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,lit);
    size_t shadow_pixels=0;
    for(size_t i=0;i<bytes;i+=4)if(lit[i]>dark[i]+8)shadow_pixels++;
    assert(shadow_pixels>30);
    IoFrame sample=frame;sample.ledger_source=0;sample.light_count=0;sample.lights=NULL;sample.shadow_light_index=-1;sample.light_tile_columns=0;
    sample.ambient_light[0]=sample.ambient_light[1]=sample.ambient_light[2]=0;
    sample.serial++;assert(renderer_draw(&r,&sample));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,dark);
    IoLight light={.position_range={20,20,4,12},.direction_type={0,0,0,1},.color_intensity={1,0,0,2}};
    sample.serial++;sample.lights=&light;sample.light_count=1;
    assert(renderer_draw(&r,&sample));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,lit);
    size_t red=0;for(size_t i=0;i<bytes;i+=4)if(lit[i]>dark[i]+20 && lit[i]>lit[i+1]+20)red++;
    assert(red>100);
    light.direction_type[0]=0;light.direction_type[1]=0;light.direction_type[2]=-1;light.direction_type[3]=2;
    light.cone[0]=0.98f;light.cone[1]=0.8f;sample.serial++;
    assert(renderer_draw(&r,&sample));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,lit);
    size_t toward=0;for(size_t i=0;i<bytes;i+=4)if(lit[i]>dark[i]+20)toward++;
    light.direction_type[2]=1;sample.serial++;
    assert(renderer_draw(&r,&sample));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,lit);
    size_t away=0;for(size_t i=0;i<bytes;i+=4)if(lit[i]>dark[i]+20)away++;
    assert(toward>100 && away==0);
    // One frame contains both sides of an ambient volume. The light cuts across
    // the test floor, leaving the other half at its original ambient level.
    sample.ambient_light[0]=.6f;
    sample.light_count=0;sample.serial++;
    assert(renderer_draw(&r,&sample));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,lit);
    light=(IoLight){.position_range={15,20,1,14},.direction_type={0,0,0,3},
                    .color_intensity={.002f,0,0,.2f},.cone={5,10,5,1}};
    sample.light_count=1;sample.serial++;
    assert(renderer_draw(&r,&sample));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,dark);
    size_t inside=0,outside=0;
    for(size_t i=0;i<bytes;i+=4)if(lit[i]>60){
        if(dark[i]+40<lit[i])inside++;
        if(dark[i]==lit[i])outside++;
    }
    assert(inside>100 && outside>100);
    assert(frame.light_tile_columns && frame.light_tile_rows && frame.light_tile_words);
    IoFrame tiled=frame;tiled.ledger_source=0;tiled.shadow_light_index=-1;tiled.serial=sample.serial+1;
    assert(renderer_draw(&r,&tiled));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,dark);
    IoFrame all_lights=tiled;all_lights.serial++;all_lights.light_tile_columns=0;
    assert(renderer_draw(&r,&all_lights));glReadPixels(0,0,640,400,GL_RGBA,GL_UNSIGNED_BYTE,lit);
    assert(memcmp(dark,lit,bytes)==0);
    free(casters);free(dark);free(lit);renderer_destroy(&r);io_app_free(app);
    puts("PASS: offscreen shadow casters, visible shadows, colored point light and spotlight direction");
}
static void check_texture_residency(void){
    IoApp *app=io_app_new();assert(app);Renderer r;assert(renderer_init(&r));
    assert(renderer_resize(&r,640,400,640,400));assert(io_app_set_viewport(app,1,640,400));
    r.texture_budget=0;
    IoFrame frame;assert(io_app_frame(app,1,&frame));
    assert(frame.texture_demand_count==3);
    assert(frame.texture_demand[0]==1 && frame.texture_demand[1]==2 && frame.texture_demand[2]==3);
    frame.instances=NULL;frame.instance_count=0;
    for(int i=0;i<4;i++)assert(renderer_draw(&r,&frame));
    assert(r.texture_count==3 && has_texture(&r,1) && has_texture(&r,2) && has_texture(&r,3));
    unsigned int red=0;for(size_t i=0;i<r.texture_count;i++)if(r.textures[i].id==1)red=r.textures[i].texture;
    unsigned char pixels[4];glBindTexture(GL_TEXTURE_2D,red);glGetTexImage(GL_TEXTURE_2D,0,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
    assert(pixels[0]==255 && pixels[1]==0 && pixels[2]==0 && pixels[3]==255);
    IoCameraId other=io_app_create_camera(app);assert(other);
    assert(io_app_set_camera_target(app,other,(IoVec3){700,700,0}));
    assert(io_app_frame(app,1,&frame));assert(frame.texture_demand_count==4);
    frame.instances=NULL;frame.instance_count=0;
    for(int i=0;i<4;i++)assert(renderer_draw(&r,&frame));
    assert(r.texture_count==4 && has_texture(&r,1) && has_texture(&r,4));
    assert(io_app_set_camera_target(app,1,(IoVec3){700,700,0}));
    assert(io_app_frame(app,1,&frame));assert(frame.texture_demand_count==3);
    frame.instances=NULL;frame.instance_count=0;
    for(size_t i=0;i<r.texture_count;i++)if(r.textures[i].id==1)r.textures[i].last_needed-=3.;
    assert(renderer_draw(&r,&frame));
    assert(!has_texture(&r,1) && glIsTexture(red)==GL_FALSE);
    assert(has_texture(&r,2) && has_texture(&r,3) && has_texture(&r,4));
    assert(io_app_set_camera_target(app,1,(IoVec3){100,100,0}));
    assert(io_app_frame(app,1,&frame));assert(frame.texture_demand_count==4);
    frame.instances=NULL;frame.instance_count=0;
    for(int i=0;i<4;i++)assert(renderer_draw(&r,&frame));
    assert(has_texture(&r,1));
    renderer_destroy(&r);io_app_free(app);
    puts("PASS: texture sharing, UV image upload, multi-camera demand, eviction and reload");
}

static void check_renderer(void) {
    IoApp *app=io_app_new();
    assert(app);
    io_app_update(app,0.125f);
    IoFrame frame;
    assert(io_app_frame(app,io_app_active_camera(app),&frame));
    frame.ledger_source=0; /* Exercise the original streaming fallback separately. */
    assert(frame.instance_count && frame.joint_count);
    Renderer r;
    assert(renderer_init(&r));
    assert(renderer_resize(&r,1280,800,1280,800));
    assert(renderer_draw(&r,&frame));
    assert(r.last_model_draw_calls>0 && r.last_submitted_triangles>0);
    assert(r.last_instance_upload_bytes==frame.instance_count*sizeof(IoInstance));
    assert(r.last_joint_upload_bytes==frame.joint_count*16*sizeof(float));
    check_contents(&r.instances,frame.instances,frame.instance_count*sizeof(IoInstance));
    check_contents(&r.joints,frame.joint_matrices,frame.joint_count*64);
    uint64_t uploads=r.instances.uploads;
    size_t models=r.model_count;
    unsigned int static_vbo=r.models[0].vbo;
    assert(renderer_draw(&r,&frame));
    assert(r.last_upload_bytes==0 && r.last_instance_upload_bytes==0 && r.last_joint_upload_bytes==0 && r.instances.uploads==uploads);

    // A different view's larger selection grows the same stream, retaining meshes.
    size_t count=2049;
    IoInstance *instances=malloc(count*sizeof(*instances));
    assert(instances);
    for(size_t i=0;i<count;i++)instances[i]=frame.instances[0];
    IoVec3 grid[4]={{0,0,0},{1,0,0},{0,0,0},{0,1,0}};
    IoFrame larger=frame;
    larger.serial+=1;
    larger.instances=instances;larger.instance_count=count;
    larger.grid=grid;larger.grid_vertex_count=4;
    assert(renderer_draw(&r,&larger));
    assert(r.instances.capacity>=count*sizeof(*instances) && r.instances.growths==2);
    assert(r.model_count==models && r.models[0].vbo==static_vbo);
    check_contents(&r.instances,instances,count*sizeof(*instances));
    check_contents(&r.grid,grid,sizeof(grid));
    size_t capacity=r.instances.capacity;

    IoFrame empty=larger;
    empty.serial+=1;empty.instances=NULL;empty.instance_count=0;
    empty.grid=NULL;empty.grid_vertex_count=0;
    empty.joint_matrices=NULL;empty.joint_count=0;
    assert(renderer_draw(&r,&empty));
    assert(r.instances.used==0 && r.instances.capacity==capacity && r.grid.used==0);
    const float identity[16]={1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1};
    check_contents(&r.joints,identity,sizeof(identity));
    assert(renderer_draw(&r,&frame));
    check_contents(&r.instances,frame.instances,frame.instance_count*sizeof(IoInstance));
    assert(r.instances.capacity==capacity);

    // A partially uploaded, rejected packet must not poison the previous serial's cache.
    IoFrame bad=larger;
    bad.serial+=10;bad.grid=NULL;
    assert(!renderer_draw(&r,&bad));
    assert(!r.frame_uploaded);
    assert(renderer_draw(&r,&frame));
    check_contents(&r.instances,frame.instances,frame.instance_count*sizeof(IoInstance));
    // A patch can only be applied to the exact previously submitted view.
    IoFrame patch=frame;
    assert(frame.instance_count>=2 && frame.instance_count<=count);
    memcpy(instances,frame.instances,frame.instance_count*sizeof(*instances));
    patch.instances=instances;
    patch.instance_updates.base_serial=frame.serial;
    patch.serial++;
    patch.instance_updates.main=(IoInstancePatch){.first=1,.count=1};
    instances[1].transform[12]+=2.f;
    assert(renderer_draw(&r,&patch));
    assert(r.last_instance_upload_bytes==sizeof(IoInstance));
    check_contents(&r.instances,instances,frame.instance_count*sizeof(*instances));
    patch.instance_updates.base_serial=patch.serial++;
    patch.instance_updates.main=(IoInstancePatch){0};
    assert(renderer_draw(&r,&patch) && r.last_instance_upload_bytes==0);
    patch.instance_updates.base_serial=patch.serial+1;
    patch.serial+=2;
    instances[0].transform[13]+=1.f;
    assert(renderer_draw(&r,&patch));
    assert(r.last_instance_upload_bytes==frame.instance_count*sizeof(IoInstance));
    check_contents(&r.instances,instances,frame.instance_count*sizeof(*instances));
    bad=frame;bad.joint_count=(size_t)r.max_joint_matrices+1;
    assert(!renderer_draw(&r,&bad));
    free(instances);
    renderer_destroy(&r);
    io_app_free(app);
}

static void check_ledger(void) {
    IoApp *app=io_app_new();assert(app);io_app_update(app,0.125f);
    IoFrame frame;assert(io_app_frame(app,1,&frame));assert(frame.ledger_source && frame.instance_count>2);
    Renderer r;assert(renderer_init(&r));assert(renderer_resize(&r,1280,800,1280,800));
    const size_t pixel_bytes=1280u*800u*4u;
    unsigned char *baseline=malloc(pixel_bytes),*incremental=malloc(pixel_bytes);assert(baseline && incremental);
    IoFrame legacy=frame;legacy.ledger_source=0;
    assert(renderer_draw(&r,&legacy));glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,baseline);
    assert(renderer_draw(&r,&frame));glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,incremental);
    assert(memcmp(baseline,incremental,pixel_bytes)==0);
    assert(r.ledger.revision==frame.serial && r.ledger.count==frame.instance_count);
    assert(r.last_instance_upload_bytes==frame.instance_count*(sizeof(LedgerRecord)+sizeof(uint32_t)));
    size_t count=frame.instance_count;
    IoInstance *items=malloc(count*sizeof(*items));assert(items);memcpy(items,frame.instances,count*sizeof(*items));
    IoRenderProposal *proposals=malloc(count*sizeof(*proposals));assert(proposals);memcpy(proposals,frame.proposals,count*sizeof(*proposals));
    uint32_t first_slot=r.ledger.draw_slots[0],last_slot=r.ledger.draw_slots[count-1];
    IoInstance tmp=items[0];items[0]=items[count-1];items[count-1]=tmp;
    IoRenderProposal swap=proposals[0];proposals[0]=proposals[count-1];proposals[count-1]=swap;
    IoFrame changed=frame;changed.instances=items;changed.proposals=proposals;changed.serial++;
    assert(renderer_draw(&r,&changed));
    assert(r.ledger.draw_slots[0]==last_slot && r.ledger.draw_slots[count-1]==first_slot);
    assert(r.last_instance_upload_bytes==count*sizeof(uint32_t));
    items[0].transform[12]+=1.f;items[0].version=++changed.serial;
    proposals[0].version=items[0].version;
    assert(renderer_draw(&r,&changed));
    assert(r.last_instance_upload_bytes==count*sizeof(uint32_t)+sizeof(LedgerRecord));
    assert(r.ledger.records[last_slot].matrix[12]==items[0].transform[12]);
    LedgerRecord gpu;glBindBuffer(GL_TEXTURE_BUFFER,r.ledger.records_gpu.id);
    glGetBufferSubData(GL_TEXTURE_BUFFER,last_slot*sizeof(gpu),sizeof(gpu),&gpu);
    assert(glGetError()==GL_NO_ERROR && gpu.matrix[12]==items[0].transform[12]);
    changed.serial++;changed.instance_count=count-1;
    assert(renderer_draw(&r,&changed));
    changed.serial++;changed.instance_count=count;
    assert(renderer_draw(&r,&changed));
    assert(r.ledger.draw_slots[count-1]==first_slot && r.last_instance_upload_bytes==count*sizeof(uint32_t));
    changed.instance_updates.base_serial=changed.serial++;
    changed.instance_updates.main=(IoInstancePatch){.first=1,.count=1};
    items[1].color[0]=0.35f;
    proposals[1].version=items[1].version=changed.serial;
    assert(renderer_draw(&r,&changed) && r.last_instance_upload_bytes==sizeof(LedgerRecord));
    check_ledger_contents(&r,&changed);
    changed.instance_updates.base_serial=changed.serial++;
    changed.instance_updates.main=(IoInstancePatch){0};
    assert(renderer_draw(&r,&changed) && r.last_instance_upload_bytes==0);
    size_t saved_limit=r.ledger.records_gpu.limit;
    r.ledger.records_gpu.limit=(count-1)*sizeof(LedgerRecord);
    assert(renderer_draw(&r,&changed) && !r.frame_source);
    check_contents(&r.instances,items,count*sizeof(IoInstance));
    r.ledger.records_gpu.limit=saved_limit;
    assert(renderer_draw(&r,&changed) && r.frame_source==changed.ledger_source);
    check_ledger_contents(&r,&changed);
    changed.instance_updates.base_serial=0;
    uint64_t accepted=r.ledger.revision;
    changed.serial++;changed.grid=NULL;changed.grid_vertex_count=1;
    assert(!renderer_draw(&r,&changed) && r.ledger.revision==accepted);
    changed.grid=frame.grid;changed.grid_vertex_count=frame.grid_vertex_count;
    assert(renderer_draw(&r,&changed) && r.ledger.revision==changed.serial);
    changed.serial++;changed.ledger_source=frame.ledger_source+1;
    assert(renderer_draw(&r,&changed) && r.ledger.count==count);
    assert(r.last_instance_upload_bytes==count*(sizeof(LedgerRecord)+sizeof(uint32_t)));
    changed.serial++;uint64_t valid=proposals[0].version;proposals[0].version=0;
    assert(!renderer_draw(&r,&changed) && r.ledger.source==0);
    proposals[0].version=valid;
    assert(renderer_draw(&r,&changed) && r.ledger.revision==changed.serial);
    IoInstance *previous=malloc(count*sizeof(*previous));assert(previous);
    memcpy(previous,frame.instances,count*sizeof(*previous));
    assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ORBIT,.x=0.01f}));
    IoFrame next;assert(io_app_frame(app,1,&next));size_t unchanged=0;
    for(size_t i=0;i<next.instance_count;i++)for(size_t j=0;j<count;j++){
        const IoInstance *a=&next.instances[i],*b=&previous[j];
        if(a->item_id==b->item_id && a->model_id==b->model_id && a->joint_offset==b->joint_offset &&
           memcmp(a->transform,b->transform,sizeof(a->transform))==0 && memcmp(a->color,b->color,sizeof(a->color))==0){
            assert(a->version==b->version);unchanged++;break;
        }
    }
    assert(unchanged && renderer_draw(&r,&next));free(previous);
    free(proposals);free(items);free(baseline);free(incremental);renderer_destroy(&r);io_app_free(app);
    puts("PASS: ledger rendering, revisions, stable slots, partial updates, and recovery");
}

static uint32_t item_mesh(const IoFrame *frame,uint64_t item) {
    for(size_t i=0;i<frame->instance_count;i++) {
        const IoInstance *instance=&frame->instances[i];
        if(instance->item_id!=item)continue;
        IoModel model;assert(io_model_get(instance->model_id,&model));
        for(size_t v=0;v<model.vertex_count;v++)for(size_t k=0;k<4;k++) {
            if(model.vertices[v].weights[k]>0.f)
                assert(instance->joint_offset+model.vertices[v].joints[k]<frame->joint_count);
        }
        return instance->model_id;
    }
    assert(!"missing visible item");return 0;
}

static void check_variants(void) {
    IoApp *app=io_app_new();assert(app);
    IoFrame frame;assert(io_app_frame(app,1,&frame));
    uint64_t runner=0;
    for(size_t i=0;i<frame.instance_count;i++) {
        IoModel model;assert(io_model_get(frame.instances[i].model_id,&model));
        for(size_t v=0;v<model.vertex_count;v++) {
            if(model.vertices[v].weights[0]>0.f)runner=frame.instances[i].item_id;
        }
    }
    assert(runner);
    IoItemState before,after;assert(io_app_item_state(app,runner,&before));
    assert(io_app_set_camera_target(app,1,before.anchor));
    assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=100.f}));
    assert(io_app_frame(app,1,&frame));
    uint32_t high=item_mesh(&frame,runner);
    Renderer r;assert(renderer_init(&r));
    assert(renderer_resize(&r,1280,800,1280,800));
    assert(renderer_draw(&r,&frame));
    unsigned int high_vbo=0;
    for(size_t i=0;i<r.model_count;i++)if(r.models[i].id==high)high_vbo=r.models[i].vbo;
    assert(high_vbo);
    assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=-100.f}));
    assert(io_app_frame(app,1,&frame));
    uint32_t low=item_mesh(&frame,runner);assert(low!=high);
    IoModel high_model,low_model;
    assert(io_model_get(high,&high_model) && io_model_get(low,&low_model));
    assert(low_model.index_count<high_model.index_count/2);
    assert(renderer_draw(&r,&frame));
    check_ledger_contents(&r,&frame);
    check_contents(&r.joints,frame.joint_matrices,frame.joint_count*64);
    size_t loaded=r.model_count;
    assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=100.f}));
    assert(io_app_frame(app,1,&frame));
    assert(item_mesh(&frame,runner)==high && renderer_draw(&r,&frame));
    assert(r.model_count==loaded);
    for(size_t i=0;i<r.model_count;i++)if(r.models[i].id==high)assert(r.models[i].vbo==high_vbo);
    assert(renderer_draw(&r,&frame) && r.last_upload_bytes==0);
    assert(io_app_item_state(app,runner,&after));
    assert(before.health==after.health && before.simulated_ticks==after.simulated_ticks);
    assert(memcmp(&before.anchor,&after.anchor,sizeof(before.anchor))==0);
    renderer_destroy(&r);io_app_free(app);
    puts("PASS: real skinned LOD switching, palette bounds/readback, and retained static GPU meshes");
}

static void check_hud(void){
    Renderer r;assert(renderer_init(&r));
    hud_set_tick_hz(&r.hud,144);
    assert(renderer_resize(&r,1280,800,1280,800));
    glClearColor(1,1,1,1);glClear(GL_COLOR_BUFFER_BIT|GL_DEPTH_BUFFER_BIT);
    glEnable(GL_DEPTH_TEST);glDisable(GL_BLEND);
    glUseProgram(0);glBindVertexArray(0);glBindBuffer(GL_ARRAY_BUFFER,0);
    IoWorkerStats stats={.status=1};hud_presented(&r.hud,10.,&stats);
    for(unsigned int i=1;i<=30;i++){
        stats.tick=i/2;hud_presented(&r.hud,10.+(double)i/60.,&stats);
    }
    assert(renderer_draw_hud(&r) && r.hud.last_upload_bytes>0);
    assert(glIsEnabled(GL_DEPTH_TEST) && !glIsEnabled(GL_BLEND));
    GLint program,vao,buffer;glGetIntegerv(GL_CURRENT_PROGRAM,&program);
    glGetIntegerv(GL_VERTEX_ARRAY_BINDING,&vao);glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&buffer);
    assert(program==0 && vao==0 && buffer==0);
    unsigned char pixel[4];glReadPixels(1260,780,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[0]<70 && pixel[1]<70 && pixel[2]<70);
    glReadPixels(1045,776,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[0]>200 && pixel[1]>150 && pixel[2]<110);
    // The fourth row's B glyph must be drawn, not clipped by the old panel size.
    glReadPixels(1045,705,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[0]>200 && pixel[1]>200 && pixel[2]>200);
    // The measured frame and update rows are below the original four-row panel.
    glReadPixels(1045,681,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[0]>200 && pixel[1]<150 && pixel[2]<150);
    glReadPixels(1045,657,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[0]>200 && pixel[1]<150 && pixel[2]<150);
    assert(renderer_draw_hud(&r) && r.hud.last_upload_bytes==0);
    assert(renderer_resize(&r,640,400,1280,800));
    assert(renderer_draw_hud(&r) && r.hud.last_upload_bytes>0);
    assert(renderer_resize(&r,1280,800,1280,800));
    IoGameView game={.enabled=1,.free_movement=1,.line_count=2};
    strcpy(game.lines[0],"ROUND BEGIN [ENTER]");
    strcpy(game.lines[1],"the road is quiet, isn't it?");
    hud_set_game(&r.hud,&game);
    assert(renderer_draw_hud(&r) && r.hud.last_upload_bytes>0);
    glReadPixels(20,780,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[0]>200 && pixel[1]>150 && pixel[2]<110);
    /* Lowercase h must produce visible white ink, not a blank dialogue sentence. */
    glReadPixels(27,763,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[0]>200 && pixel[1]>200 && pixel[2]>200);
    hud_set_game(&r.hud,&game);
    assert(renderer_draw_hud(&r) && r.hud.last_upload_bytes==0);
    renderer_destroy(&r);
    puts("PASS: HUD pixels, GL state restoration, cached upload, and HiDPI resize");
}

static void check_game_feedback(void){
    IoApp *app=io_app_new();assert(app);
    Renderer r;assert(renderer_init(&r));assert(r.stencil_bits>0);
    assert(renderer_resize(&r,1280,800,1280,800));
    IoFrame frame;assert(io_app_frame(app,1,&frame));
    const size_t bytes=1280*800*4;
    unsigned char *before=malloc(bytes),*after=malloc(bytes);assert(before&&after);
    assert(renderer_draw(&r,&frame));glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,before);
    IoGameView game;assert(io_app_game_view(app,&game));assert(game.selected_item==2);
    hud_set_game(&r.hud,&game);assert(renderer_draw(&r,&frame));
    glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,after);
    size_t outline=0;for(size_t p=0;p<bytes;p+=4)
        if(after[p]>240 && after[p+1]>190 && after[p+2]<60 && memcmp(before+p,after+p,3))outline++;
    assert(outline>20);
    assert(!glIsEnabled(GL_STENCIL_TEST));
    game.projectile_count=1;game.projectiles[0]=(IoProjectileView){.position={0,0,4},.radius=0.3f};
    hud_set_game(&r.hud,&game);assert(renderer_draw(&r,&frame));
    const float *m=frame.clip_from_world;
    int x=(int)((m[8]*4+m[12]+1)*640),y=(int)((m[9]*4+m[13]+1)*400);
    unsigned char pixel[4];glReadPixels(x,y,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[2]>220 && pixel[1]>180);
    game.damage_count=1;game.damage[0]=(IoDamageText){.x=600,.y=600,.alpha=1,.amount=8};
    hud_set_game(&r.hud,&game);assert(renderer_draw_hud(&r));
    glReadPixels(592,192,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[0]>240 && pixel[1]>140 && pixel[1]<190 && pixel[2]<80);
    assert(hud_contains_point(&r.hud,20,20));assert(!hud_contains_point(&r.hud,600,400));
    free(before);free(after);renderer_destroy(&r);io_app_free(app);
    puts("PASS: selected mesh silhouette, projectile glow, damage numbers and UI hit exclusion");
}

static void capture_camera(const char *name, const unsigned char *pixels){
    char path[128];snprintf(path,sizeof(path),"build/camera-%s.ppm",name);
    FILE *f=fopen(path,"wb");assert(f);fprintf(f,"P6\n1280 800\n255\n");
    for(int y=799;y>=0;y--)for(int x=0;x<1280;x++)assert(fwrite(pixels+((size_t)y*1280+x)*4,1,3,f)==3);
    assert(fclose(f)==0);
}

static void check_camera_depth_sweep(IoApp *app, Renderer *r, unsigned char *pixels){
    unsigned char *reference=malloc(1280*800*4);assert(reference);
    assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=logf(5.f)/0.12f}));
    for(int step=0;step<120;step++){
        io_app_update(app,1.f/60.f);
        IoFrame frame;assert(io_app_frame(app,1,&frame));
        IoInstance surfaces[2];size_t found=0;
        for(size_t i=0;i<frame.instance_count;i++)if(frame.instances[i].item_id<=2){
            assert(found<2);surfaces[frame.instances[i].item_id-1]=frame.instances[i];found++;
        }
        assert(found==2);
        // Use the real path and floor, but remove occluders from this pixel test.
        IoFrame isolated=frame;isolated.ledger_source=0;isolated.grid_vertex_count=0;isolated.joint_count=0;
        isolated.instances=&surfaces[1];isolated.instance_count=1;
        isolated.serial=UINT64_MAX;
        assert(renderer_draw(r,&isolated));
        glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,reference);
        for(int order=0;order<2;order++){
            if(order){IoInstance tmp=surfaces[0];surfaces[0]=surfaces[1];surfaces[1]=tmp;}
            isolated.instances=surfaces;isolated.instance_count=2;
            isolated.serial=UINT64_MAX-1-(uint64_t)order;
            assert(renderer_draw(r,&isolated));
            glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
            const float *m=frame.clip_from_world;
            size_t checked=0,wrong=0;
            for(int ix=0;ix<5;ix++)for(int iy=0;iy<37;iy++){
                float wx=48.8f+ix*0.6f,wy=41.f+iy*0.5f,wz=-0.01f;
                float w=m[3]*wx+m[7]*wy+m[11]*wz+m[15];
                int x=(int)(((m[0]*wx+m[4]*wy+m[8]*wz+m[12])/w+1)*640);
                int y=(int)(((m[1]*wx+m[5]*wy+m[9]*wz+m[13])/w+1)*400);
                if(w<=0 || x<2 || x>=1278 || y<2 || y>=798)continue;
                size_t at=((size_t)y*1280+x)*4;checked++;
                for(int c=0;c<3;c++)if(abs((int)pixels[at+c]-(int)reference[at+c])>3){wrong++;break;}
            }
            assert(checked>50);
            if(wrong){
                fprintf(stderr,"Depth sweep step %d, order %d: %zu/%zu path samples obscured by lower floor\n",step,order,wrong,checked);
                assert(renderer_draw(r,&frame));
                glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
                capture_camera("depth-failure",pixels);
            }
            assert(wrong==0);
        }
        if(step==2){
            assert(renderer_draw(r,&frame));
            glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
            capture_camera("transition",pixels);
        }
    }
    free(reference);
    puts("PASS: 120 eased zoom frames retain path/floor depth separation in both draw orders");
}

static void check_camera(void){
    IoApp *app=io_app_new();assert(app);
    Renderer r;assert(renderer_init(&r));
    assert(renderer_resize(&r,1280,800,1280,800));
    const size_t bytes=1280*800*4;
    unsigned char *pixels=malloc(bytes);assert(pixels);
    const float steps[]={0.f,7.635756f,5.776227f,-13.411983f};
    const char *names[]={"ortho","blend","perspective","return"};
    for(size_t i=0;i<4;i++){
        assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=steps[i]}));
        for(int tick=0;tick<120;tick++)io_app_update(app,1.f/60.f);
        IoFrame frame;assert(io_app_frame(app,1,&frame));
        const float *m=frame.clip_from_world;
        float convergence=sqrtf(m[3]*m[3]+m[7]*m[7]+m[11]*m[11]);
        if(i==0 || i==3)assert(convergence==0.f);else assert(convergence>0.f);
        assert(frame.instance_count>0 && frame.joint_count==65);
        assert(renderer_draw(&r,&frame));
        glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
        assert(glGetError()==GL_NO_ERROR);
        // Every stage retains the animated character, not merely a valid empty frame.
        size_t red=0;
        for(size_t p=0;p<bytes;p+=4)if(pixels[p]>pixels[p+1]*1.4f && pixels[p]>pixels[p+2]*1.4f && pixels[p]>90)red++;
        assert(red>100);
        capture_camera(names[i],pixels);
        // Perspective billboard sizing/placement uses the same homogeneous w.
        IoGameView game={.enabled=1,.projectile_count=1};
        game.projectiles[0]=(IoProjectileView){.position={50,50,4},.radius=0.3f};
        hud_set_game(&r.hud,&game);assert(renderer_draw(&r,&frame));
        float w=m[3]*50+m[7]*50+m[11]*4+m[15];
        int x=(int)(((m[0]*50+m[4]*50+m[8]*4+m[12])/w+1)*640);
        int y=(int)(((m[1]*50+m[5]*50+m[9]*4+m[13])/w+1)*400);
        assert(x>=0 && x<1280 && y>=0 && y<800);
        unsigned char pixel[4];glReadPixels(x,y,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
        assert(pixel[2]>220 && pixel[1]>180);
        game.enabled=0;hud_set_game(&r.hud,&game);
    }
    check_camera_depth_sweep(app,&r,pixels);
    free(pixels);renderer_destroy(&r);io_app_free(app);
    puts("PASS: orthographic/blended/perspective skinned drawing, reversible zoom and depth-correct projectiles");
}

static void dungeon_move(IoApp *app,int ticks,float forward){
    for(int i=0;i<ticks;i++){
        IoFrame f;assert(io_app_frame(app,1,&f));
        float x=f.clip_from_world[0],y=f.clip_from_world[4],length=hypotf(x,y);
        assert(io_app_game_action(app,2,0,-y/length*forward,x/length*forward));
        io_app_update(app,1.f/60.f);
    }
}
static void check_dungeon(void){
    IoApp *app=io_app_new();assert(app);
    Renderer r;assert(renderer_init(&r));assert(renderer_resize(&r,1280,800,1280,800));
    unsigned char *pixels=malloc(1280*800*4);assert(pixels);
    IoGameView game;assert(io_app_game_view(app,&game));assert(game.enabled && game.free_movement && game.selected_item);
    uint64_t hero=game.selected_item;IoItemState state;
    io_app_update(app,0.1f);
    dungeon_move(app,60,1);
    assert(io_app_item_state(app,hero,&state));assert(fabsf(state.anchor.y-54.6f)<0.02f);
    IoFrame jog;assert(io_app_frame(app,1,&jog));assert(renderer_draw(&r,&jog));
    glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);capture_camera("dungeon-jog",pixels);
    dungeon_move(app,60,-1);assert(io_app_game_action(app,2,0,0,0));
    assert(io_app_game_action(app,4,0,0,0));io_app_update(app,0.2f);
    assert(io_app_item_state(app,hero,&state));assert(state.anchor.z>0.3f);
    for(int i=0;i<100;i++)io_app_update(app,1.f/60.f);
    dungeon_move(app,300,1);
    assert(io_app_item_state(app,hero,&state));assert(state.anchor.y>50.13f && state.anchor.y<50.17f);
    assert(io_app_game_action(app,12,1,0,0));dungeon_move(app,260,1);
    /* The player, not an interior rig, chooses the low doorway angle. */
    assert(io_app_game_action(app,8,0,-0.785398163f,-0.528213f));
    assert(io_app_item_state(app,hero,&state));assert(state.anchor.y>45.8f && state.anchor.y<46.2f);
    assert(io_app_game_action(app,2,0,0,0));assert(io_app_game_action(app,12,0,0,0));
    for(int i=0;i<30;i++)io_app_update(app,1.f/60.f);
    assert(io_app_game_view(app,&game));
    bool crouched=false;for(uint32_t i=0;i<game.line_count;i++)if(strstr(game.lines[i],"CROUCHED"))crouched=true;
    assert(crouched);
    for(int stage=0;stage<2;stage++){
        if(stage)dungeon_move(app,360,1);
        IoFrame frame;assert(io_app_frame(app,1,&frame));assert(frame.joint_count==65);
        assert(renderer_draw(&r,&frame));glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
        size_t red=0;for(size_t p=0;p<1280*800*4;p+=4)if(pixels[p]>pixels[p+1]*1.4f && pixels[p]>pixels[p+2]*1.4f && pixels[p]>90)red++;
        fprintf(stderr,"Dungeon %s: %zu character pixels\n",stage?"chamber":"passage",red);
        capture_camera(stage?"dungeon-chamber":"dungeon-passage",pixels);
        assert(red>100);
        if(stage){
            assert(io_app_game_action(app,2,0,0,0));
            assert(!io_app_game_action(app,13,0,0,0));
            for(int i=0;i<360;i++)io_app_update(app,1.f/60.f);
            assert(io_app_frame(app,1,&frame));float following[16];memcpy(following,frame.clip_from_world,sizeof(following));
            assert(renderer_draw(&r,&frame));glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
            capture_camera("dungeon-free-orbit",pixels);
            IoItemState before,after;assert(io_app_item_state(app,hero,&before));
            dungeon_move(app,30,-1);
            assert(io_app_item_state(app,hero,&after));assert(fabsf(after.anchor.y-before.anchor.y)>0.1f);
            assert(io_app_frame(app,1,&frame));
            assert(memcmp(following,frame.clip_from_world,sizeof(following))!=0);
            assert(io_app_game_action(app,2,0,0,0));assert(io_app_game_action(app,8,0,0.4f,0.1f));
            for(int i=0;i<120;i++)io_app_update(app,1.f/60.f);
            assert(io_app_frame(app,1,&frame));assert(memcmp(following,frame.clip_from_world,sizeof(following))!=0);
            assert(renderer_draw(&r,&frame));
        }
        if(!stage){
            for(int orbit=0;orbit<72;orbit++){
                assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ORBIT,.x=6.283185307f/72.f}));
                if(orbit%18==0)assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=(orbit/18)%2?4.f:-4.f}));
                io_app_update(app,1.f/60.f);
                assert(io_app_frame(app,1,&frame));
                const float *m=frame.clip_from_world;
                float k2=m[3]*m[3]+m[7]*m[7]+m[11]*m[11];
                float distance=1.f/sqrtf(k2);
                assert(isfinite(distance) && distance>0.05f && distance<=35.01f);
                assert(renderer_draw(&r,&frame));
            }
            assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=-20.f}));
            for(int i=0;i<120;i++)io_app_update(app,1.f/60.f);
            assert(io_app_frame(app,1,&frame));
            float wide_k2=frame.clip_from_world[3]*frame.clip_from_world[3]+frame.clip_from_world[7]*frame.clip_from_world[7]+frame.clip_from_world[11]*frame.clip_from_world[11];
            assert(isfinite(wide_k2) && wide_k2>0.f);
            assert(renderer_draw(&r,&frame));
            glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
            capture_camera("dungeon-passage-wide",pixels);
            assert(io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=10.f}));
        }
    }
    assert(io_app_game_view(app,&game));
    bool standing=false;for(uint32_t i=0;i<game.line_count;i++)if(strstr(game.lines[i],"STANDING"))standing=true;
    assert(standing);
    free(pixels);renderer_destroy(&r);io_app_free(app);
    puts("PASS: jogging, native jump, physical lintel blocking, crouch clearance, auto-stand and visible interior character");
    puts("PASS: user-directed passage orbit, collision-limited zoom and room-independent follow");
}

static void editor_click(EditorUi *ui,IoApp *app,int x,int y){
    SDL_Event event={.type=SDL_MOUSEBUTTONDOWN};event.button.button=SDL_BUTTON_LEFT;event.button.x=x;event.button.y=y;
    assert(editor_ui_event(ui,app,&event));event.type=SDL_MOUSEBUTTONUP;assert(editor_ui_event(ui,app,&event));
}
static void check_editor(void){
    assert(sizeof(IoEditorView)==1028);
    IoApp *app=io_app_new();assert(app);EditorUi ui;assert(editor_ui_init(&ui,app));
    editor_ui_refresh(&ui,app,1280,800);assert(ui.view.enabled&&!ui.view.playing&&!ui.view.dirty);
    assert(!io_app_editor_enable(app));
    IoGameView game;assert(io_app_game_view(app,&game));IoItemState before,after;
    assert(io_app_item_state(app,game.selected_item,&before));
    assert(!io_app_game_action(app,2,0,0,1));io_app_update(app,0.25f);
    assert(io_app_item_state(app,game.selected_item,&after));assert(memcmp(&before.anchor,&after.anchor,sizeof(IoVec3))==0);
    editor_click(&ui,app,50,190);assert(ui.view.selected==1);
    IoFrame frame;assert(io_app_frame(app,1,&frame));assert(frame.grid_vertex_count==44);
    assert(ui.view.envelope);
    editor_click(&ui,app,1140,85);assert(!ui.editing);
    assert(!io_app_editor_command(app,IO_EDIT_SET,0,0,7));
    assert(!io_app_editor_command(app,IO_EDIT_CAPTURE,0,0,0));
    editor_click(&ui,app,1140,178);assert(ui.editing);
    SDL_Event text={.type=SDL_TEXTINPUT};snprintf(text.text.text,sizeof(text.text.text),"0.8");assert(editor_ui_event(&ui,app,&text));
    SDL_Event key={.type=SDL_KEYDOWN};key.key.keysym.sym=SDLK_w;assert(editor_ui_event(&ui,app,&key));
    key.key.keysym.sym=SDLK_RETURN;assert(editor_ui_event(&ui,app,&key));assert(!ui.editing&&ui.view.values[3]==.8f&&ui.view.dirty);
    assert(!io_app_editor_command(app,IO_EDIT_SET,0,1,100));
    editor_click(&ui,app,40,90);assert(ui.view.values[3]==.7f&&!ui.view.dirty);
    editor_click(&ui,app,140,90);assert(ui.view.values[3]==.8f&&ui.view.dirty);
    Renderer r;assert(renderer_init(&r));assert(renderer_resize(&r,1280,800,1280,800));
    unsigned char *pixels=malloc(1280*800*4);assert(pixels);
    for(int preview=0;preview<2;preview++){
        if(preview)editor_click(&ui,app,50,500);
        assert(io_app_frame(app,1,&frame));assert(renderer_draw(&r,&frame));
        if(!preview)assert(renderer_draw_guides(&r,&frame));
        assert(editor_ui_draw(&ui));
        glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
        size_t gold=0;for(size_t p=0;p<1280*800*4;p+=4)if(pixels[p]>200&&pixels[p+1]>130&&pixels[p+2]<100)gold++;
        assert(gold>1000);capture_camera(preview?"editor-rig":"editor-volume",pixels);
    }
    editor_click(&ui,app,50,610);assert(ui.view.trajectory&&!ui.view.preview);
    assert(io_app_frame(app,1,&frame));assert(frame.guide_ends[0]==44&&frame.guide_ends[1]>44&&frame.guide_ends[2]==frame.grid_vertex_count);
    assert(frame.grid_vertex_count<3000);
    assert(renderer_draw(&r,&frame));assert(renderer_draw_guides(&r,&frame));assert(editor_ui_draw(&ui));
    glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
    size_t cyan=0,orange=0;
    for(size_t p=0;p<1280*800*4;p+=4){
        if(pixels[p]<100&&pixels[p+1]>150&&pixels[p+2]>180)cyan++;
        if(pixels[p]>180&&pixels[p+1]>90&&pixels[p+1]<165&&pixels[p+2]<100)orange++;
    }
    assert(cyan>100&&orange>100);capture_camera("editor-trajectory",pixels);
    float fov=ui.view.values[15];editor_click(&ui,app,1254,369);assert(ui.view.values[15]==fov+2);
    assert(io_app_frame(app,1,&frame));assert(renderer_draw(&r,&frame));assert(renderer_draw_guides(&r,&frame));
    IoFrame bad=frame;bad.guide_ends[1]=frame.grid_vertex_count+2;assert(!renderer_draw_guides(&r,&bad));
    key.key.keysym.sym=SDLK_F5;assert(editor_ui_event(&ui,app,&key));assert(ui.view.playing);
    assert(!io_app_editor_command(app,IO_EDIT_SET,0,0,5));
    assert(io_app_game_action(app,4,0,0,0));io_app_update(app,0.2f);
    assert(io_app_item_state(app,game.selected_item,&after));assert(after.anchor.z>before.anchor.z+.2f);
    assert(editor_ui_event(&ui,app,&key));assert(!ui.view.playing&&ui.view.values[3]==.8f&&ui.view.dirty);
    assert(io_app_item_state(app,game.selected_item,&after));assert(memcmp(&before.anchor,&after.anchor,sizeof(IoVec3))==0);
    SDL_Event click={.type=SDL_MOUSEBUTTONDOWN};click.button.x=600;click.button.y=400;click.button.button=SDL_BUTTON_LEFT;
    assert(!editor_ui_event(&ui,app,&click));
    editor_click(&ui,app,50,255);assert(ui.view.portal && ui.view.selected==3 && ui.view.values[6]==3);
    assert(io_app_editor_command(app,IO_EDIT_SET,0,6,2.8f));assert(io_app_editor_command(app,IO_EDIT_COMMIT,0,0,0));
    assert(!io_app_editor_command(app,IO_EDIT_SET,0,6,100));
    assert(io_app_frame(app,1,&frame));assert(frame.grid_vertex_count==10);
    assert(renderer_draw(&r,&frame));assert(renderer_draw_guides(&r,&frame));editor_ui_refresh(&ui,app,1280,800);assert(editor_ui_draw(&ui));
    glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);capture_camera("editor-portal",pixels);
    editor_click(&ui,app,40,90);assert(ui.view.values[6]==3);
    editor_click(&ui,app,50,190);editor_click(&ui,app,50,645);assert(ui.view.portal&&ui.view.count==6);
    editor_click(&ui,app,40,90);assert(ui.view.count==5);
    free(pixels);editor_ui_destroy(&ui);renderer_destroy(&r);io_app_free(app);
    puts("PASS: native editor controls, portal authoring/validation/undo, trajectory guides and isolated play/stop");
}

static void check_attention(void){
    IoApp *app=io_app_new();assert(app);
    Renderer r;assert(renderer_init(&r));assert(renderer_resize(&r,1280,800,1280,800));
    unsigned char *pixels=malloc(1280*800*4);assert(pixels);
    IoGameView game;assert(io_app_game_view(app,&game));assert(game.meter_count==2);
    assert(strcmp(game.meters[0].label,"RUNNER ATTENTION")==0);
    assert(strcmp(game.meters[1].label,"FOCUS")==0);
    float peak=0.f,peak_focus=0.f,previous=0.f;
    bool hidden=false,partial=false,decayed=false;
    for(int step=0;step<1800;step++){
        io_app_update(app,1.f/60.f);
        IoFrame frame;assert(io_app_frame(app,1,&frame));
        assert(io_app_game_view(app,&game));assert(game.meter_count==2);
        for(unsigned int i=0;i<2;i++)assert(isfinite(game.meters[i].value)&&game.meters[i].value>=0.f&&game.meters[i].value<=1.f);
        assert(game.meters[0].x==game.meters[1].x);
        assert(fabsf(game.meters[1].y-game.meters[0].y-game.meters[0].width*.24f)<.001f);
        float focus=game.meters[1].value,attention=game.meters[0].value;
        peak_focus=fmaxf(peak_focus,focus);
        assert(attention<=peak_focus+1e-6f);
        hidden|=focus==0.f;partial|=focus>0.f&&focus<.99f;
        decayed|=focus==0.f&&attention<previous&&attention>.1f;
        previous=attention;peak=fmaxf(peak,attention);
        if(step==60||step==240||step==600){
            assert(renderer_draw(&r,&frame));hud_set_game(&r.hud,&game);assert(renderer_draw_hud(&r));
            glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
            capture_camera(step==60?"attention-visible":step==240?"attention-covered":"attention-return",pixels);
            const IoWorldMeter *meter=&game.meters[0];
            int x=(int)(meter->x-meter->width*.42f),y=799-(int)(meter->y+meter->width*.175f);
            assert(x>=0&&x<1280&&y>=0&&y<800);
            const unsigned char *pixel=pixels+(y*1280+x)*4;
            if(attention>.05f)assert(pixel[0]>200 && pixel[1]>150 && pixel[2]<100);
        }
    }
    assert(hidden&&partial&&decayed&&peak>.5f);
    IoGameView before=game;
    // The target is now the camera pivot; yaw alone keeps its head centered.
    assert(io_app_game_action(app,8,0,.3f,.2f));io_app_update(app,0.f);
    assert(io_app_game_view(app,&game));
    assert(fabsf(before.meters[0].x-game.meters[0].x)>1.f||fabsf(before.meters[0].y-game.meters[0].y)>1.f);
    free(pixels);renderer_destroy(&r);io_app_free(app);
    puts("PASS: NPC awareness of player, directional focus gauges, decay and orbit projection");
}

static void check_attention_controls(IoApp *app,Renderer *r){
    AttentionUi ui;assert(attention_ui_init(&ui));
    attention_ui_refresh(&ui,app,1280,800);
    assert(ui.available&&ui.applied.has_pursuit&&ui.applied.fov_degrees==240);
    assert(!io_app_tune_attention(app,ui.applied.observer,ui.applied.target,NAN,.5f));
    SDL_Event e={0};e.type=SDL_MOUSEBUTTONDOWN;e.button.button=SDL_BUTTON_LEFT;
    e.button.x=192;e.button.y=640;
    assert(attention_ui_event(&ui,&e)&&ui.drag==1);
    e.type=SDL_MOUSEMOTION;e.motion.x=900;e.motion.y=640;
    assert(attention_ui_event(&ui,&e));
    assert(ui.desired.fov_degrees==360);
    e.type=SDL_MOUSEBUTTONUP;e.button.button=SDL_BUTTON_LEFT;e.button.x=900;e.button.y=640;
    assert(attention_ui_event(&ui,&e)&&!ui.drag);
    attention_ui_submit(&ui,app);attention_ui_refresh(&ui,app,1280,800);
    assert(ui.applied.fov_degrees==360&&!ui.pending);
    e.type=SDL_MOUSEBUTTONDOWN;e.button.x=192;e.button.y=692;
    assert(attention_ui_event(&ui,&e)&&ui.drag==2);
    attention_ui_submit(&ui,app);attention_ui_refresh(&ui,app,1280,800);
    assert(fabsf(ui.applied.notice_attention-.51f)<.001f);
    e.type=SDL_WINDOWEVENT;e.window.event=SDL_WINDOWEVENT_FOCUS_LOST;
    attention_ui_event(&ui,&e);assert(!ui.drag);
    e=(SDL_Event){0};e.type=SDL_KEYDOWN;e.key.keysym.sym=SDLK_F2;
    assert(attention_ui_event(&ui,&e)&&ui.hidden);
    assert(attention_ui_event(&ui,&e)&&!ui.hidden);
    e=(SDL_Event){0};e.type=SDL_MOUSEBUTTONDOWN;e.button.button=SDL_BUTTON_LEFT;
    e.button.x=90;e.button.y=768;
    assert(attention_ui_event(&ui,&e));attention_ui_submit(&ui,app);
    attention_ui_refresh(&ui,app,1280,800);
    assert(ui.applied.fov_degrees==240&&fabsf(ui.applied.notice_attention-.18f)<.001f);
    IoFrame frame;assert(io_app_frame(app,1,&frame));assert(renderer_draw(r,&frame));
    assert(attention_ui_draw(&ui));
    unsigned char *pixels=malloc(1280*800*4);assert(pixels);
    glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
    capture_camera("attention-sliders",pixels);free(pixels);
    assert(glGetError()==GL_NO_ERROR);
    attention_ui_destroy(&ui);
    puts("PASS: live vision sliders, clamped dragging, focus release, hide and reset");
}

static void check_pursuit(void){
    IoApp *app=io_app_new();assert(app);
    Renderer r;assert(renderer_init(&r));assert(renderer_resize(&r,1280,800,1280,800));
    check_attention_controls(app,&r);
    unsigned char *pixels=malloc(1280*800*4);assert(pixels);
    bool patrol=false,chase=false,tagged=false;
    IoGameView game;
    for(int step=0;step<2400;step++){
        io_app_update(app,1.f/60.f);
        assert(io_app_game_view(app,&game));assert(game.meter_count==2);
        assert(strstr(game.lines[0],"CAT AND MOUSE"));
        const char *capture=NULL;
        for(unsigned int i=0;i<game.line_count;i++){
            if(!patrol&&strstr(game.lines[i],": PATROL")){patrol=true;capture="cat-mouse-patrol";}
            if(!chase&&strstr(game.lines[i],": CHASE")){chase=true;capture="cat-mouse-chase";}
            if(!tagged&&strstr(game.lines[i],": TAGGED")){tagged=true;capture="cat-mouse-tagged";}
        }
        if(capture){
            IoFrame frame;assert(io_app_frame(app,1,&frame));
            assert(renderer_draw(&r,&frame));hud_set_game(&r.hud,&game);assert(renderer_draw_hud(&r));
            glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
            capture_camera(capture,pixels);
        }
        if(tagged)break;
    }
    assert(patrol&&chase&&tagged);
    IoItemState before,after;
    assert(io_app_item_state(app,game.selected_item,&before));
    assert(io_app_game_action(app,2,0,1.f,0.f));
    for(int step=0;step<30;step++)io_app_update(app,1.f/60.f);
    assert(io_app_item_state(app,game.selected_item,&after));
    assert(hypotf(after.anchor.x-before.anchor.x,after.anchor.y-before.anchor.y)>.2f);
    free(pixels);renderer_destroy(&r);io_app_free(app);
    puts("PASS: cat-and-mouse arena renders, patrol/chase/tag HUD and player escape movement");
}

static void check_reaction_meters(void){
    IoApp *app=io_app_new();assert(app);
    Renderer r;assert(renderer_init(&r));assert(renderer_resize(&r,1280,800,1280,800));
    unsigned char *pixels=malloc(1280*800*4);assert(pixels);
    for(int i=0;i<600;i++)io_app_update(app,1.f/60.f);
    IoFrame frame;assert(io_app_frame(app,1,&frame));
    IoGameView game;assert(io_app_game_view(app,&game));assert(game.meter_count==6);
    for(unsigned int i=0;i<6;i++)assert(game.meters[i].width>5.f);
    assert(game.meters[0].label[0]=='E'&&game.meters[1].label[0]=='A');
    assert(renderer_draw(&r,&frame));hud_set_game(&r.hud,&game);assert(renderer_draw_hud(&r));
    glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);capture_camera("reactions",pixels);
    float original=game.meters[0].width;
    assert(io_app_dispatch(app,(IoAction){IO_ACTION_ZOOM,-4.f,0.f,0}));io_app_update(app,0.f);
    assert(io_app_game_view(app,&game));assert(game.meter_count==6);
    assert(game.meters[0].width<original);
    assert(io_app_frame(app,1,&frame));assert(renderer_draw(&r,&frame));
    hud_set_game(&r.hud,&game);assert(renderer_draw_hud(&r));
    glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);capture_camera("reactions-wide",pixels);
    free(pixels);renderer_destroy(&r);io_app_free(app);
    puts("PASS: per-NPC evidence/attention meters scale with world zoom");
}

static void check_weapon(void){
    IoApp *app=io_app_new();assert(app);
    Renderer r;assert(renderer_init(&r));assert(renderer_resize(&r,1280,800,1280,800));
    assert(io_app_set_viewport(app,1,1280,800));
    unsigned char *pixels=malloc(1280*800*4);assert(pixels);
    for(int phase=0;phase<5;phase++){
        if(phase==1){assert(io_app_game_action(app,15,1,.15f,-.2f));for(int i=0;i<10;i++)io_app_update(app,1.f/120.f);assert(io_app_game_action(app,14,1,0,0));assert(io_app_game_action(app,5,0,0,0));}
        if(phase==2){assert(io_app_game_action(app,14,0,0,0));assert(io_app_game_action(app,2,0,1,0));assert(io_app_game_action(app,15,1,-.15f,.2f));}
        if(phase==3){assert(io_app_game_action(app,14,0,0,0));assert(io_app_game_action(app,2,0,0,0));}
        if(phase==4){assert(io_app_game_action(app,15,1,-.15f,.2f));for(int i=0;i<10;i++)io_app_update(app,1.f/120.f);assert(io_app_game_action(app,14,1,0,0));}
        for(int i=0;i<(phase==1||phase==4?26:phase==2?12:90);i++)io_app_update(app,1.f/120.f);
        IoFrame frame;assert(io_app_frame(app,1,&frame));
        IoGameView game;assert(io_app_game_view(app,&game));assert(game.aim_crosshair);
        assert(renderer_draw(&r,&frame));hud_set_game(&r.hud,&game);assert(renderer_draw_hud(&r));
        glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
        capture_camera(phase==0?"weapon-guard":phase==1?"weapon-attack":phase==2?"weapon-moving":phase==3?"weapon-release":"weapon-left",pixels);
    }
    free(pixels);renderer_destroy(&r);io_app_free(app);
    puts("PASS: sword guard, mouse-guided right and left cuts, movement and interrupted recovery");
}

static void check_combat_aim(void){
    IoApp *app=io_app_new();assert(app);
    Renderer r;assert(renderer_init(&r));assert(renderer_resize(&r,1280,800,1280,800));
    assert(io_app_set_viewport(app,1,1280,800));
    assert(io_app_game_action(app,6,0,0,0));
    for(int i=0;i<90;i++)io_app_update(app,1.f/60.f);
    unsigned char *pixels=malloc(1280*800*4);assert(pixels);
    for(int phase=0;phase<4;phase++){
        if(phase==1){
            assert(io_app_game_action(app,8,0,-.2f,-.1f));
            for(int i=0;i<12;i++)io_app_update(app,1.f/60.f);
        }
        if(phase==2){
            assert(io_app_game_action(app,3,0,0,0));
            for(int i=0;i<14;i++)io_app_update(app,1.f/60.f);
        }
        if(phase==3){
            assert(io_app_game_action(app,2,0,1,0));
            for(int i=0;i<35;i++)io_app_update(app,1.f/240.f);
        }
        IoFrame frame;assert(io_app_frame(app,1,&frame));
        IoGameView game;assert(io_app_game_view(app,&game));
        assert(game.aim_crosshair&&isfinite(game.aim_x)&&isfinite(game.aim_y));
        assert(game.aim_x>0&&game.aim_x<1280&&game.aim_y>0&&game.aim_y<800);
        assert(renderer_draw(&r,&frame));hud_set_game(&r.hud,&game);assert(renderer_draw_hud(&r));
        glReadPixels(0,0,1280,800,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
        capture_camera(phase==0?"combat-neutral":phase==1?"combat-aim":phase==2?"combat-strike":"combat-moving",pixels);
    }
    assert(io_app_game_action(app,6,0,0,0));io_app_update(app,1.f/60.f);
    IoGameView game;assert(io_app_game_view(app,&game));assert(!game.aim_crosshair);
    free(pixels);renderer_destroy(&r);io_app_free(app);
    puts("PASS: combat reticle, torso aim, strike and exploration restoration");
}

static void check_reticle_history(void){
    Renderer r;assert(renderer_init(&r));assert(renderer_resize(&r,1280,800,1280,800));
    IoFrame frame={0};
    for(int i=0;i<4;i++)frame.clip_from_world[i*5]=1.f;
    IoGameView game={.aim_crosshair=1,.aim_y=400};
    unsigned char pixel[4];
    for(int i=0;i<40;i++){
        game.aim_x=100.f+20.f*i;
        hud_set_game(&r.hud,&game);
        assert(renderer_draw(&r,&frame));assert(renderer_draw_hud(&r));
        glReadPixels((int)game.aim_x,399,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
        assert(pixel[0]>200&&pixel[1]>200&&pixel[2]>200);
        for(int old=0;old<i;old++){
            glReadPixels(100+20*old,399,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
            assert(pixel[0]<60&&pixel[1]<60&&pixel[2]<60);
        }
    }
    renderer_destroy(&r);
    puts("PASS: 40 moving reticle positions, no pixels retained at any previous position (cached scene frame)");
}

int main(int argc,char **argv) {
    assert(setenv("IO_RENDER_LEDGER","1",1)==0);
    bool textures=argc==2 && strcmp(argv[1],"--textures")==0;
    bool lighting=argc==2 && strcmp(argv[1],"--lighting")==0;
    bool grass=argc==2 && strcmp(argv[1],"--grass")==0;
    bool weapon=argc==2 && strcmp(argv[1],"--weapon")==0;
    bool reticle=argc==2 && strcmp(argv[1],"--reticle")==0;
    bool variants=argc==2 && strcmp(argv[1],"--variants")==0;
    bool game=argc==2 && strcmp(argv[1],"--game")==0;
    bool camera=argc==2 && strcmp(argv[1],"--camera")==0;
    bool dungeon=argc==2 && strcmp(argv[1],"--dungeon")==0;
    bool editor=argc==2 && strcmp(argv[1],"--editor")==0;
    bool attention=argc==2 && strcmp(argv[1],"--attention")==0;
    bool pursuit=argc==2 && strcmp(argv[1],"--pursuit")==0;
    bool reactions=argc==2 && strcmp(argv[1],"--reactions")==0;
    bool combat=argc==2 && strcmp(argv[1],"--combat")==0;
    if(textures)assert(setenv("IO_SCENE","tests/fixtures/texture-residency.json",1)==0);
    if(lighting)assert(setenv("IO_SCENE","tests/fixtures/lighting.json",1)==0);
    if(grass)assert(setenv("IO_SCENE","tests/fixtures/grass-rendering.json",1)==0);
    if(variants)assert(setenv("IO_SCENE","assets/street-kit/variants-demo.json",1)==0);
    if(game)assert(setenv("IO_SCENE","assets/game/encounter.json",1)==0);
    if(camera)assert(setenv("IO_SCENE","assets/camera/zoom.json",1)==0);
    if(dungeon||editor)assert(setenv("IO_SCENE","assets/dungeon/entry.json",1)==0);
    if(attention)assert(setenv("IO_SCENE","assets/dungeon/attention.json",1)==0);
    if(pursuit)assert(setenv("IO_SCENE","assets/dungeon/cat-mouse.json",1)==0);
    if(reactions)assert(setenv("IO_SCENE","assets/dungeon/reactions.json",1)==0);
    if(combat)assert(setenv("IO_SCENE","assets/dungeon/battle-combat.json",1)==0);
    if(weapon)assert(setenv("IO_SCENE","assets/dungeon/weapon-lab.json",1)==0);
    assert(SDL_Init(SDL_INIT_VIDEO)==0);
    SDL_GL_SetAttribute(SDL_GL_CONTEXT_MAJOR_VERSION,4);
    SDL_GL_SetAttribute(SDL_GL_CONTEXT_MINOR_VERSION,1);
    SDL_GL_SetAttribute(SDL_GL_CONTEXT_PROFILE_MASK,SDL_GL_CONTEXT_PROFILE_CORE);
    SDL_GL_SetAttribute(SDL_GL_STENCIL_SIZE,8);
    SDL_GL_SetAttribute(SDL_GL_DEPTH_SIZE,24);
    if(camera||reticle){SDL_GL_SetAttribute(SDL_GL_MULTISAMPLEBUFFERS,1);SDL_GL_SetAttribute(SDL_GL_MULTISAMPLESAMPLES,4);}
    SDL_Window *window=SDL_CreateWindow("io buffer tests",0,0,1280,800,SDL_WINDOW_OPENGL|SDL_WINDOW_HIDDEN);
    assert(window);
    SDL_GLContext context=SDL_GL_CreateContext(window);
    assert(context && SDL_GL_MakeCurrent(window,context)==0);
    if(!textures && !camera && !dungeon && !editor && !attention && !pursuit && !combat && !reticle && !weapon)check_hud();
    if(grass)check_grass();
    else if(lighting)check_lighting();
    else if(textures)check_texture_residency();
    else if(weapon)check_weapon();
    else if(reticle)check_reticle_history();
    else if(combat)check_combat_aim();
    else if(reactions)check_reaction_meters();
    else if(pursuit)check_pursuit();
    else if(attention)check_attention();
    else if(editor)check_editor();
    else if(dungeon)check_dungeon();
    else if(camera)check_camera();
    else if(game)check_game_feedback();
    else if(variants)check_variants();
    else {
        check_stream(GL_ARRAY_BUFFER);
        check_stream(GL_TEXTURE_BUFFER);
        check_renderer();
        check_ledger();
    }
    SDL_GL_DeleteContext(context);
    SDL_DestroyWindow(window);
    SDL_Quit();
    puts("PASS: GPU contents, capacity growth/reuse, empty frames, overflow rejection, cached frames, and view switching");
    return 0;
}
