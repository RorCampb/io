#include "renderer.h"
#include <OpenGL/gl3.h>
#include <SDL2/SDL.h>
#include <stdio.h>
#include <stdlib.h>
#include <limits.h>
#include <math.h>

static const char *vertex_source =
    "#version 410 core\n"
    "layout(location=0) in vec3 position;\n"
    "layout(location=1) in mat4 model;\n"
    "layout(location=5) in vec3 color;\n"
    "uniform mat4 clip_from_world;\n"
    "out VertexData { vec3 color; } vertex;\n"
    "void main(){ gl_Position=clip_from_world*model*vec4(position,1.0); vertex.color=color; }\n";
static const char *geometry_source =
    "#version 410 core\n"
    "layout(lines) in;\n"
    "layout(triangle_strip,max_vertices=4) out;\n"
    "in VertexData { vec3 color; } vertex[];\n"
    "out vec3 edge_color; noperspective out float edge_offset;\n"
    "uniform vec2 viewport; uniform float line_width;\n"
    "void emit_edge(vec4 p, vec2 offset, float side, vec3 color){\n"
    " gl_Position=p+vec4(offset*side*p.w,0.0,0.0);\n"
    " edge_offset=side*(line_width*0.5+1.0); edge_color=color; EmitVertex(); }\n"
    "void main(){\n"
    " vec4 a=gl_in[0].gl_Position,b=gl_in[1].gl_Position;\n"
    " vec3 ca=vertex[0].color,cb=vertex[1].color;\n"
    " float da=a.z+a.w,db=b.z+b.w; if(da<0.0 && db<0.0) return;\n"
    " if(da<0.0){float t=da/(da-db);a=mix(a,b,t);ca=mix(ca,cb,t);}\n"
    " else if(db<0.0){float t=db/(db-da);b=mix(b,a,t);cb=mix(cb,ca,t);}\n"
    " if(a.w<=0.000001 || b.w<=0.000001) return;\n"
    " vec2 delta=(b.xy/b.w-a.xy/a.w)*viewport;\n"
    " float len=length(delta); if(len<0.0001) return;\n"
    " vec2 normal=vec2(-delta.y,delta.x)/len;\n"
    " vec2 offset=normal*(line_width*0.5+1.0)*2.0/viewport;\n"
    " emit_edge(a,offset,1.0,ca); emit_edge(a,offset,-1.0,ca);\n"
    " emit_edge(b,offset,1.0,cb); emit_edge(b,offset,-1.0,cb); EndPrimitive(); }\n";
static const char *fragment_source =
    "#version 410 core\n"
    "in vec3 edge_color; noperspective in float edge_offset;\n"
    "uniform float line_width; out vec4 output_color;\n"
    "void main(){ float half_width=line_width*0.5+1.0;\n"
    " float coverage=1.0-smoothstep(half_width-1.0,half_width,abs(edge_offset));\n"
    " if(coverage<=0.0) discard; output_color=vec4(edge_color,coverage); }\n";
static const char *solid_vertex_source =
    "#version 410 core\n"
    "layout(location=0) in vec3 position;\n"
    "layout(location=1) in mat4 legacy_model;\n"
    "layout(location=5) in vec3 legacy_color;\n"
    "layout(location=6) in vec3 normal;\n"
    "layout(location=7) in vec4 material_color;\n"
    "layout(location=8) in vec3 emission;\n"
    "layout(location=9) in uvec4 joints;\n"
    "layout(location=10) in vec4 weights;\n"
    "layout(location=11) in uint legacy_joint_offset;\n"
    "layout(location=12) in vec2 uv;\n"
    "layout(location=13) in uint ledger_slot;\n"
    "uniform bool ledger_mode; uniform usamplerBuffer ledger_records;\n"
    "uniform samplerBuffer joint_matrices;\n"
    "uniform vec2 outline_offset;\n"
    "uniform mat4 clip_from_world;\n"
    "out vec3 surface_color; out vec3 world_position; out vec3 world_normal; out vec3 surface_emission; out vec2 surface_uv;\n"
    "mat4 joint(uint i,uint joint_offset){ int at=int((joint_offset+i)*4u); return mat4(texelFetch(joint_matrices,at),\n"
    " texelFetch(joint_matrices,at+1),texelFetch(joint_matrices,at+2),texelFetch(joint_matrices,at+3)); }\n"
    "void main(){ mat4 model=legacy_model; vec3 color=legacy_color; uint joint_offset=legacy_joint_offset;\n"
    " if(ledger_mode){int at=int(ledger_slot)*6; model=mat4(uintBitsToFloat(texelFetch(ledger_records,at)),uintBitsToFloat(texelFetch(ledger_records,at+1)),uintBitsToFloat(texelFetch(ledger_records,at+2)),uintBitsToFloat(texelFetch(ledger_records,at+3))); color=uintBitsToFloat(texelFetch(ledger_records,at+4).xyz); joint_offset=texelFetch(ledger_records,at+5).x;}\n"
    " mat4 skin=mat4(1.0);\n"
    " if(dot(weights,vec4(1.0))>0.0) skin=weights.x*joint(joints.x,joint_offset)+weights.y*joint(joints.y,joint_offset)+weights.z*joint(joints.z,joint_offset)+weights.w*joint(joints.w,joint_offset);\n"
    " mat4 transform=model*skin; vec4 p=transform*vec4(position,1.0); world_position=p.xyz;\n"
    " world_normal=vec3(0.0);\n"
    " if(dot(normal,normal)>0.0) world_normal=normalize(transpose(inverse(mat3(transform)))*normal);\n"
    " gl_Position=clip_from_world*p; gl_Position.xy+=outline_offset*gl_Position.w; surface_color=color*material_color.rgb; surface_emission=emission; surface_uv=uv; }\n";
static const char *solid_fragment_source =
    "#version 410 core\n"
    "in vec3 surface_color; in vec3 world_position; in vec3 world_normal; in vec3 surface_emission; in vec2 surface_uv; out vec4 output_color;\n"
    "uniform bool outline_mode;\n"
    "uniform sampler2D base_map,normal_map,mr_map; uniform bool has_base,has_normal,has_mr;\n"
    "uniform float normal_strength,roughness_factor,metallic_factor;\n"
    "void main(){ if(outline_mode){output_color=vec4(1.0,0.86,0.12,1.0);return;} vec3 face_normal=cross(dFdx(world_position),dFdy(world_position));\n"
    " vec3 n=normalize(dot(world_normal,world_normal)>0.000001 ? world_normal : face_normal);\n"
    " if(has_normal){vec3 p1=dFdx(world_position),p2=dFdy(world_position);vec2 t1=dFdx(surface_uv),t2=dFdy(surface_uv);\n"
    " float det=t1.x*t2.y-t1.y*t2.x;vec3 t=(p1*t2.y-p2*t1.y)*sign(det),b=(p2*t1.x-p1*t2.x)*sign(det); if(abs(det)>1e-12 && dot(t,t)>1e-12 && dot(b,b)>1e-12){\n"
    " vec3 map=texture(normal_map,surface_uv).xyz*2.0-1.0; map.xy*=normal_strength;n=normalize(normalize(t)*map.x+normalize(b)*map.y+n*map.z);}}\n"
    " float light=0.3+0.7*abs(dot(n,normalize(vec3(0.4,-0.6,1.0))));\n"
    " vec3 base=surface_color*(has_base?texture(base_map,surface_uv).rgb:vec3(1.0));\n"
    " vec3 linear_color=base*light+surface_emission;\n"
    " if(has_mr){vec4 m=texture(mr_map,surface_uv);float rough=clamp(m.g*roughness_factor,0.04,1.0);\n"
    " float metal=clamp(m.b*metallic_factor,0.0,1.0);vec3 l=normalize(vec3(0.4,-0.6,1.0));\n"
    " float spec=pow(max(dot(reflect(-l,n),normalize(vec3(0.0,-1.0,1.0))),0.0),mix(128.0,2.0,rough));\n"
    " linear_color+=mix(vec3(0.04),base,metal)*spec*(1.0-rough)*0.5;}\n"
    " output_color=vec4(pow(clamp(linear_color,0.0,1.0),vec3(1.0/2.2)),1.0); }\n";

static const char *effect_vertex_source=
    "#version 410 core\nlayout(location=0) in vec3 position;layout(location=1) in float radius;\n"
    "uniform mat4 clip_from_world;uniform float pixel_scale;\n"
    "void main(){gl_Position=clip_from_world*vec4(position,1);gl_PointSize=clamp(2.0*radius*pixel_scale/max(gl_Position.w,0.000001),4.0,128.0);}\n";
static const char *effect_fragment_source=
    "#version 410 core\nout vec4 output_color;void main(){float r=length(gl_PointCoord*2.0-1.0);\n"
    "if(r>1.0)discard;float a=1.0-smoothstep(0.45,1.0,r);\n"
    "output_color=vec4(mix(vec3(0.1,0.65,1.0),vec3(0.9,1.0,1.0),1.0-r),a);}\n";

static GLuint compile_shader(GLenum type,const char *source) {
    GLuint shader=glCreateShader(type);
    glShaderSource(shader,1,&source,NULL); glCompileShader(shader);
    GLint ok=0;glGetShaderiv(shader,GL_COMPILE_STATUS,&ok);
    if(!ok){
        char log[4096];glGetShaderInfoLog(shader,sizeof(log),NULL,log);
        fprintf(stderr,"Shader compile failed: %s\n",log);glDeleteShader(shader);return 0;
    }
    return shader;
}

bool renderer_init(Renderer *r) {
    *r=(Renderer){0};r->frame_serial=UINT64_MAX;
    r->texture_budget=256u*1024u*1024u;
    GLuint vertex=compile_shader(GL_VERTEX_SHADER,vertex_source);
    GLuint geometry=compile_shader(GL_GEOMETRY_SHADER,geometry_source);
    GLuint fragment=compile_shader(GL_FRAGMENT_SHADER,fragment_source);
    GLuint solid_vertex=compile_shader(GL_VERTEX_SHADER,solid_vertex_source);
    GLuint solid_fragment=compile_shader(GL_FRAGMENT_SHADER,solid_fragment_source);
    if(!vertex||!geometry||!fragment||!solid_vertex||!solid_fragment){
        if(vertex)glDeleteShader(vertex);
        if(geometry)glDeleteShader(geometry);
        if(fragment)glDeleteShader(fragment);
        if(solid_vertex)glDeleteShader(solid_vertex);
        if(solid_fragment)glDeleteShader(solid_fragment);
        return false;
    }
    r->program=glCreateProgram();
    glAttachShader(r->program,vertex);glAttachShader(r->program,geometry);glAttachShader(r->program,fragment);
    glLinkProgram(r->program);
    glDeleteShader(vertex);glDeleteShader(geometry);glDeleteShader(fragment);
    r->solid_program=glCreateProgram();
    glAttachShader(r->solid_program,solid_vertex);glAttachShader(r->solid_program,solid_fragment);
    glLinkProgram(r->solid_program);
    glDeleteShader(solid_vertex);glDeleteShader(solid_fragment);
    GLint ok=0;glGetProgramiv(r->program,GL_LINK_STATUS,&ok);
    if(!ok){
        char log[4096];glGetProgramInfoLog(r->program,sizeof(log),NULL,log);
        fprintf(stderr,"Shader link failed: %s\n",log);renderer_destroy(r);return false;
    }
    glGetProgramiv(r->solid_program,GL_LINK_STATUS,&ok);
    if(!ok){
        char log[4096];glGetProgramInfoLog(r->solid_program,sizeof(log),NULL,log);
        fprintf(stderr,"Solid shader link failed: %s\n",log);renderer_destroy(r);return false;
    }
    r->matrix_uniform=glGetUniformLocation(r->program,"clip_from_world");
    r->viewport_uniform=glGetUniformLocation(r->program,"viewport");
    r->width_uniform=glGetUniformLocation(r->program,"line_width");
    r->solid_matrix_uniform=glGetUniformLocation(r->solid_program,"clip_from_world");
    r->joints_uniform=glGetUniformLocation(r->solid_program,"joint_matrices");
    r->ledger_uniform=glGetUniformLocation(r->solid_program,"ledger_records");
    r->ledger_mode_uniform=glGetUniformLocation(r->solid_program,"ledger_mode");
    r->base_sampler=glGetUniformLocation(r->solid_program,"base_map");
    r->normal_sampler=glGetUniformLocation(r->solid_program,"normal_map");
    r->mr_sampler=glGetUniformLocation(r->solid_program,"mr_map");
    r->has_base=glGetUniformLocation(r->solid_program,"has_base");
    r->has_normal=glGetUniformLocation(r->solid_program,"has_normal");
    r->has_mr=glGetUniformLocation(r->solid_program,"has_mr");
    r->normal_scale=glGetUniformLocation(r->solid_program,"normal_strength");
    r->roughness=glGetUniformLocation(r->solid_program,"roughness_factor");
    r->metallic=glGetUniformLocation(r->solid_program,"metallic_factor");
    /* Supply a complete texture even for untextured materials. */
    const unsigned char white[4]={255,255,255,255};
    glGenTextures(1,&r->white_texture);
    for(int unit=0;unit<4;unit++){
        glActiveTexture(GL_TEXTURE0+unit);glBindTexture(GL_TEXTURE_2D,r->white_texture);
    }
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
    glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA8,1,1,0,GL_RGBA,GL_UNSIGNED_BYTE,white);
    glActiveTexture(GL_TEXTURE0);
    r->outline_offset_uniform=glGetUniformLocation(r->solid_program,"outline_offset");
    r->outline_mode_uniform=glGetUniformLocation(r->solid_program,"outline_mode");
    glGetFramebufferAttachmentParameteriv(GL_DRAW_FRAMEBUFFER,GL_STENCIL,GL_FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE,&r->stencil_bits);
    GLuint effect_vertex=compile_shader(GL_VERTEX_SHADER,effect_vertex_source);
    GLuint effect_fragment=compile_shader(GL_FRAGMENT_SHADER,effect_fragment_source);
    if(!effect_vertex||!effect_fragment){if(effect_vertex)glDeleteShader(effect_vertex);if(effect_fragment)glDeleteShader(effect_fragment);renderer_destroy(r);return false;}
    r->effect_program=glCreateProgram();glAttachShader(r->effect_program,effect_vertex);glAttachShader(r->effect_program,effect_fragment);
    glLinkProgram(r->effect_program);glDeleteShader(effect_vertex);glDeleteShader(effect_fragment);
    glGetProgramiv(r->effect_program,GL_LINK_STATUS,&ok);if(!ok){renderer_destroy(r);return false;}
    r->effect_matrix_uniform=glGetUniformLocation(r->effect_program,"clip_from_world");
    r->effect_scale_uniform=glGetUniformLocation(r->effect_program,"pixel_scale");
    glGenVertexArrays(1,&r->effect_vao);glBindVertexArray(r->effect_vao);
    glGenBuffers(1,&r->effect_vbo);glBindBuffer(GL_ARRAY_BUFFER,r->effect_vbo);
    glBufferData(GL_ARRAY_BUFFER,4*sizeof(IoProjectileView),NULL,GL_DYNAMIC_DRAW);
    glEnableVertexAttribArray(0);glVertexAttribPointer(0,3,GL_FLOAT,GL_FALSE,sizeof(IoProjectileView),(void *)offsetof(IoProjectileView,position));
    glEnableVertexAttribArray(1);glVertexAttribPointer(1,1,GL_FLOAT,GL_FALSE,sizeof(IoProjectileView),(void *)offsetof(IoProjectileView,radius));
    glBindVertexArray(0);
    glGetIntegerv(GL_MAX_TEXTURE_BUFFER_SIZE,&r->max_joint_matrices);
    if(r->max_joint_matrices<=0 || !render_ledger_init(&r->ledger,(size_t)r->max_joint_matrices)){renderer_destroy(r);return false;}
    r->max_joint_matrices/=4;
    if(r->max_joint_matrices<=0 ||
       !dynamic_buffer_init(&r->instances,GL_ARRAY_BUFFER,1024*sizeof(IoInstance),PTRDIFF_MAX) ||
       !dynamic_buffer_init(&r->grid,GL_ARRAY_BUFFER,1024*sizeof(IoVec3),PTRDIFF_MAX) ||
       !dynamic_buffer_init(&r->joints,GL_TEXTURE_BUFFER,4096*16*sizeof(float),
                            (size_t)r->max_joint_matrices*16*sizeof(float))){
        renderer_destroy(r);return false;
    }
    glGenTextures(1,&r->joint_texture);
    glGenVertexArrays(1,&r->grid_vao);glBindVertexArray(r->grid_vao);
    glBindBuffer(GL_ARRAY_BUFFER,r->grid.id);
    glEnableVertexAttribArray(0);
    glVertexAttribPointer(0,3,GL_FLOAT,GL_FALSE,sizeof(IoVec3),(void *)0);
    glBindVertexArray(0);
    glEnable(GL_BLEND);glBlendFunc(GL_SRC_ALPHA,GL_ONE_MINUS_SRC_ALPHA);
    glEnable(GL_DEPTH_TEST);glDepthFunc(GL_LEQUAL);
    glEnable(GL_MULTISAMPLE);
    GLint samples=0;glGetIntegerv(GL_SAMPLES,&samples);
    fprintf(stderr,"OpenGL %s; %dx MSAA; GPU instancing and shader-antialiased edges\n",glGetString(GL_VERSION),samples);
    if(!hud_init(&r->hud)){renderer_destroy(r);return false;}
    if(glGetError()!=GL_NO_ERROR){renderer_destroy(r);return false;}
    return true;
}
void renderer_destroy(Renderer *r) {
    glDeleteBuffers(1,&r->effect_vbo);glDeleteVertexArrays(1,&r->effect_vao);
    if(r->effect_program)glDeleteProgram(r->effect_program);
    hud_destroy(&r->hud);
    for(size_t i=0;i<r->model_count;i++){
        glDeleteBuffers(1,&r->models[i].vbo);glDeleteBuffers(1,&r->models[i].ebo);
        glDeleteVertexArrays(1,&r->models[i].vao);
    }
    free(r->models);
    for(size_t i=0;i<r->texture_count;i++)glDeleteTextures(1,&r->textures[i].texture);
    fprintf(stderr,"Texture cache: count=%zu, approximate_bytes=%zu, uploads=%llu, evictions=%llu\n",
            r->texture_count,r->texture_bytes,(unsigned long long)r->texture_uploads,
            (unsigned long long)r->texture_evictions);
    free(r->textures);
    dynamic_buffer_report(&r->instances,"instances");
    dynamic_buffer_report(&r->grid,"grid");
    dynamic_buffer_report(&r->joints,"joints");
    dynamic_buffer_report(&r->ledger.records_gpu,"ledger records");
    dynamic_buffer_report(&r->ledger.draw_gpu,"ledger draw slots");
    dynamic_buffer_destroy(&r->instances);dynamic_buffer_destroy(&r->grid);
    dynamic_buffer_destroy(&r->joints);glDeleteTextures(1,&r->joint_texture);glDeleteTextures(1,&r->white_texture);
    render_ledger_destroy(&r->ledger);
    glDeleteVertexArrays(1,&r->grid_vao);
    if(r->program)glDeleteProgram(r->program);
    if(r->solid_program)glDeleteProgram(r->solid_program);
    *r=(Renderer){0};
}
bool renderer_resize(Renderer *r,int w,int h,int dw,int dh) {
    if(w<=0||h<=0||dw<=0||dh<=0)return false;
    if(r->width==w&&r->height==h&&r->drawable_width==dw&&r->drawable_height==dh)return true;
    r->width=w;r->height=h;r->drawable_width=dw;r->drawable_height=dh;r->pixel_scale=(float)dw/w;
    glViewport(0,0,dw,dh);
    fprintf(stderr,"Window: %dx%d; framebuffer: %dx%d\n",w,h,dw,dh);
    return true;
}
bool renderer_draw_hud(Renderer *r){
    if(!hud_draw(&r->hud,r->width,r->height))return false;
    r->last_upload_bytes+=r->hud.last_upload_bytes;
    return true;
}
static RenderModel *get_model(Renderer *r,uint32_t id) {
    for(size_t i=0;i<r->model_count;i++)if(r->models[i].id==id)return &r->models[i];
    IoModel source;
    if(!io_model_get(id,&source)||source.index_count>INT_MAX)return NULL;
    RenderModel *models=realloc(r->models,(r->model_count+1)*sizeof(*models));
    if(!models)return NULL;
    r->models=models;
    RenderModel *m=&r->models[r->model_count++];
    *m=(RenderModel){.id=id,.index_count=(int)source.index_count,.topology=source.topology,
                     .parts=source.parts,.part_count=source.part_count};
    glGenVertexArrays(1,&m->vao);glBindVertexArray(m->vao);
    glGenBuffers(1,&m->vbo);glBindBuffer(GL_ARRAY_BUFFER,m->vbo);
    glBufferData(GL_ARRAY_BUFFER,(GLsizeiptr)(source.vertex_count*sizeof(IoVertex)),source.vertices,GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);
    glVertexAttribPointer(0,3,GL_FLOAT,GL_FALSE,sizeof(IoVertex),(void *)offsetof(IoVertex,position));
    glEnableVertexAttribArray(6);glVertexAttribPointer(6,3,GL_FLOAT,GL_FALSE,sizeof(IoVertex),(void *)offsetof(IoVertex,normal));
    glEnableVertexAttribArray(7);glVertexAttribPointer(7,4,GL_FLOAT,GL_FALSE,sizeof(IoVertex),(void *)offsetof(IoVertex,color));
    glEnableVertexAttribArray(8);glVertexAttribPointer(8,3,GL_FLOAT,GL_FALSE,sizeof(IoVertex),(void *)offsetof(IoVertex,emission));
    glEnableVertexAttribArray(9);glVertexAttribIPointer(9,4,GL_UNSIGNED_INT,sizeof(IoVertex),(void *)offsetof(IoVertex,joints));
    glEnableVertexAttribArray(10);glVertexAttribPointer(10,4,GL_FLOAT,GL_FALSE,sizeof(IoVertex),(void *)offsetof(IoVertex,weights));
    // Texture coordinates are shared by the material's texture maps.
    glEnableVertexAttribArray(12);glVertexAttribPointer(12,2,GL_FLOAT,GL_FALSE,sizeof(IoVertex),(void *)offsetof(IoVertex,uv));
    glGenBuffers(1,&m->ebo);glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,m->ebo);
    glBufferData(GL_ELEMENT_ARRAY_BUFFER,(GLsizeiptr)(source.index_count*sizeof(uint32_t)),source.indices,GL_STATIC_DRAW);
    return m;
}
static RenderTexture *get_texture(Renderer *r,uint32_t id){
    for(size_t i=0;i<r->texture_count;i++)if(r->textures[i].id==id){
        r->textures[i].last_needed=r->texture_now;return &r->textures[i];
    }
    IoTexture source;
    if(!io_texture_get(id,&source) || !source.rgba || !source.width || !source.height ||
       source.width>INT_MAX || source.height>INT_MAX ||
       source.width>SIZE_MAX/4/source.height || source.byte_count!=(size_t)source.width*source.height*4)return NULL;
    if(source.byte_count>SIZE_MAX-source.byte_count/3 ||
       r->texture_bytes>SIZE_MAX-source.byte_count-source.byte_count/3)return NULL;
    GLuint tex=0;glActiveTexture(GL_TEXTURE7);glGenTextures(1,&tex);glBindTexture(GL_TEXTURE_2D,tex);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,(GLint)source.wrap_s);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,(GLint)source.wrap_t);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,(GLint)source.min_filter);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,(GLint)source.mag_filter);
    glTexImage2D(GL_TEXTURE_2D,0,source.srgb?GL_SRGB8_ALPHA8:GL_RGBA8,(GLsizei)source.width,(GLsizei)source.height,0,GL_RGBA,GL_UNSIGNED_BYTE,source.rgba);
    glGenerateMipmap(GL_TEXTURE_2D);
    if(glGetError()!=GL_NO_ERROR || !tex){glDeleteTextures(1,&tex);return NULL;}
    RenderTexture *textures=realloc(r->textures,(r->texture_count+1)*sizeof(*textures));
    if(!textures){glDeleteTextures(1,&tex);return NULL;}
    r->textures=textures;
    RenderTexture *result=&r->textures[r->texture_count++];
    size_t bytes=source.byte_count+source.byte_count/3; /* approximate mip payload */
    *result=(RenderTexture){.id=id,.texture=tex,.bytes=bytes,.last_needed=r->texture_now};
    r->texture_bytes+=bytes;
    r->texture_uploads++;
    return result;
}
static bool wanted_texture(const IoFrame *frame,uint32_t id){
    size_t lo=0,hi=frame->texture_demand_count;
    while(lo<hi){size_t mid=lo+(hi-lo)/2;if(frame->texture_demand[mid]<id)lo=mid+1;else hi=mid;}
    return lo<frame->texture_demand_count && frame->texture_demand[lo]==id;
}
static bool update_textures(Renderer *r,const IoFrame *frame){
    if(frame->texture_demand_count && !frame->texture_demand)return false;
    r->texture_now=(double)SDL_GetPerformanceCounter()/(double)SDL_GetPerformanceFrequency();
    for(size_t i=0;i<r->texture_count;i++)
        if(wanted_texture(frame,r->textures[i].id))r->textures[i].last_needed=r->texture_now;
    size_t count=frame->texture_demand_count,scanned=0;
    if(count)r->texture_cursor%=count;else r->texture_cursor=0;
    while(scanned<count && scanned<32){
        uint32_t id=frame->texture_demand[r->texture_cursor];
        r->texture_cursor=(r->texture_cursor+1)%count;scanned++;
        bool found=false;for(size_t i=0;i<r->texture_count;i++)if(r->textures[i].id==id){found=true;break;}
        if(!found){if(!get_texture(r,id))return false;break;}
    }
    return true;
}
static void trim_textures(Renderer *r){
    for(size_t i=0;i<r->texture_count && r->texture_bytes>r->texture_budget;){
        RenderTexture *t=&r->textures[i];
        if(r->texture_now-t->last_needed<=2.){i++;continue;}
        glDeleteTextures(1,&t->texture);r->texture_bytes-=t->bytes;
        r->texture_evictions++;
        r->textures[i]=r->textures[--r->texture_count];
    }
}
static bool bind_material_texture(Renderer *r,uint32_t id,GLenum unit,GLint present){
    if(!id){glActiveTexture(unit);glBindTexture(GL_TEXTURE_2D,r->white_texture);glUniform1i(present,0);return true;}
    RenderTexture *texture=get_texture(r,id);if(!texture)return false;
    glActiveTexture(unit);glBindTexture(GL_TEXTURE_2D,texture->texture);glUniform1i(present,1);return true;
}
static void instance_attributes(Renderer *r,RenderModel *model,size_t start,bool ledger){
    if(ledger){
        glBindVertexArray(model->vao);glBindBuffer(GL_ARRAY_BUFFER,r->ledger.draw_gpu.id);
        for(GLuint i=1;i<=5;i++)glDisableVertexAttribArray(i);
        glDisableVertexAttribArray(11);
        glEnableVertexAttribArray(13);glVertexAttribDivisor(13,1);
        glVertexAttribIPointer(13,1,GL_UNSIGNED_INT,sizeof(uint32_t),(void *)(start*sizeof(uint32_t)));
        return;
    }
    glBindVertexArray(model->vao);glBindBuffer(GL_ARRAY_BUFFER,r->instances.id);
    glDisableVertexAttribArray(13);
    glEnableVertexAttribArray(11);glVertexAttribDivisor(11,1);
    glVertexAttribIPointer(11,1,GL_UNSIGNED_INT,sizeof(IoInstance),
        (void *)(start*sizeof(IoInstance)+offsetof(IoInstance,joint_offset)));
    for(GLuint i=0;i<4;i++){
        glEnableVertexAttribArray(1+i);glVertexAttribDivisor(1+i,1);
        size_t offset=start*sizeof(IoInstance)+offsetof(IoInstance,transform)+i*4*sizeof(float);
        glVertexAttribPointer(1+i,4,GL_FLOAT,GL_FALSE,sizeof(IoInstance),(void *)offset);
    }
    glEnableVertexAttribArray(5);glVertexAttribDivisor(5,1);
    glVertexAttribPointer(5,3,GL_FLOAT,GL_FALSE,sizeof(IoInstance),
        (void *)(start*sizeof(IoInstance)+offsetof(IoInstance,color)));
}
bool renderer_draw_guides(Renderer *r,const IoFrame *frame){
    if(!r->frame_uploaded||r->frame_serial!=frame->serial||frame->grid_vertex_count>INT_MAX||
       frame->grid_vertex_count>r->grid.used/sizeof(IoVec3))return false;
    size_t end=0;
    for(int i=0;i<3;i++){
        if(frame->guide_ends[i]<end||frame->guide_ends[i]>frame->grid_vertex_count||frame->guide_ends[i]%2)return false;
        end=frame->guide_ends[i];
    }
    GLint program,vao;glGetIntegerv(GL_CURRENT_PROGRAM,&program);glGetIntegerv(GL_VERTEX_ARRAY_BINDING,&vao);
    GLboolean depth=glIsEnabled(GL_DEPTH_TEST);glDisable(GL_DEPTH_TEST);
    glUseProgram(r->program);glBindVertexArray(r->grid_vao);
    glUniformMatrix4fv(r->matrix_uniform,1,GL_FALSE,frame->clip_from_world);
    glUniform2f(r->viewport_uniform,(float)r->drawable_width,(float)r->drawable_height);
    glUniform1f(r->width_uniform,1.2f*r->pixel_scale);
    for(GLuint i=0;i<4;i++){GLfloat column[4]={0,0,0,0};column[i]=1.f;glVertexAttrib4fv(1+i,column);}
    const float colors[3][3]={{1.f,.78f,.2f},{.2f,.9f,1.f},{1.f,.5f,.2f}};
    size_t first=0;
    for(int i=0;i<3;i++){
        glVertexAttrib3fv(5,colors[i]);
        glDrawArrays(GL_LINES,(GLint)first,(GLsizei)(frame->guide_ends[i]-first));
        first=frame->guide_ends[i];
    }
    if(depth)glEnable(GL_DEPTH_TEST);
    glUseProgram((GLuint)program);glBindVertexArray((GLuint)vao);
    return glGetError()==GL_NO_ERROR;
}
bool renderer_draw(Renderer *r,const IoFrame *frame) {
    r->last_upload_bytes=0;
    r->last_instance_upload_bytes=0;r->last_joint_upload_bytes=0;r->last_grid_upload_bytes=0;
    r->last_model_draw_calls=0;r->last_submitted_triangles=0;
    if(frame->joint_count>(size_t)r->max_joint_matrices)return false;
    if(frame->instance_count>INT_MAX||frame->grid_vertex_count>INT_MAX)return false;
    if(!update_textures(r,frame))return false;
    if(!r->frame_uploaded || frame->serial!=r->frame_serial || frame->ledger_source!=r->frame_source){
        r->frame_uploaded=false;
        const float identity[16]={1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1};
        size_t instance_bytes=0;
        if((frame->ledger_source ? !render_ledger_sync(&r->ledger,frame,&instance_bytes) :
             !dynamic_buffer_upload(&r->instances,frame->instances,frame->instance_count,sizeof(IoInstance))) ||
           !dynamic_buffer_upload(&r->grid,frame->grid,frame->grid_vertex_count,sizeof(IoVec3)) ||
           !dynamic_buffer_upload(&r->joints,frame->joint_count?frame->joint_matrices:identity,
                                  frame->joint_count?frame->joint_count:1,16*sizeof(float))){
            fprintf(stderr,"Frame streaming upload rejected or failed\n");return false;
        }
        glActiveTexture(GL_TEXTURE0);glBindTexture(GL_TEXTURE_BUFFER,r->joint_texture);
        glTexBuffer(GL_TEXTURE_BUFFER,GL_RGBA32F,r->joints.id);
        if(glGetError()!=GL_NO_ERROR)return false;
        r->last_instance_upload_bytes=frame->ledger_source?instance_bytes:r->instances.used;
        r->last_upload_bytes=r->last_instance_upload_bytes+r->grid.used+r->joints.used;
        r->last_grid_upload_bytes=r->grid.used;
        r->last_joint_upload_bytes=r->joints.used;
        r->frame_serial=frame->serial;
        r->frame_source=frame->ledger_source;
        if(frame->ledger_source)r->ledger.revision=frame->serial;
        r->frame_uploaded=true;
    }
    glStencilMask(0xff);
    glClearColor(0.13f,0.17f,0.19f,1.);glClear(GL_COLOR_BUFFER_BIT|GL_DEPTH_BUFFER_BIT|GL_STENCIL_BUFFER_BIT);
    glUseProgram(r->program);
    glUniformMatrix4fv(r->matrix_uniform,1,GL_FALSE,frame->clip_from_world);
    glUniform2f(r->viewport_uniform,(float)r->drawable_width,(float)r->drawable_height);
    glUniform1f(r->width_uniform,0.65f*r->pixel_scale);
    glBindVertexArray(r->grid_vao);
    for(GLuint i=0;i<4;i++){
        GLfloat column[4]={0,0,0,0};column[i]=1.f;
        glVertexAttrib4fv(1+i,column);
    }
    glVertexAttrib3f(5,0.28f,0.24f,0.06f);
    glDrawArrays(GL_LINES,0,(GLsizei)frame->grid_vertex_count);
    glUseProgram(r->solid_program);
    glActiveTexture(GL_TEXTURE0);glBindTexture(GL_TEXTURE_BUFFER,r->joint_texture);
    glUniform1i(r->joints_uniform,0);
    glUniform1i(r->ledger_uniform,4);glUniform1i(r->ledger_mode_uniform,frame->ledger_source!=0);
    glActiveTexture(GL_TEXTURE4);
    glBindTexture(GL_TEXTURE_BUFFER,r->ledger.texture);
    glUniform1i(r->base_sampler,1);glUniform1i(r->normal_sampler,2);glUniform1i(r->mr_sampler,3);
    glUniformMatrix4fv(r->solid_matrix_uniform,1,GL_FALSE,frame->clip_from_world);
    glUniform2f(r->outline_offset_uniform,0,0);glUniform1i(r->outline_mode_uniform,0);
    for(size_t start=0;start<frame->instance_count;){
        uint32_t id=frame->ledger_source?frame->proposals[start].model_id:frame->instances[start].model_id;
        size_t end=start+1;
        while(end<frame->instance_count&&(frame->ledger_source?frame->proposals[end].model_id:frame->instances[end].model_id)==id)end++;
        RenderModel *model=get_model(r,id);
        if(!model){fprintf(stderr,"Missing render model %u\n",id);return false;}
        instance_attributes(r,model,start,frame->ledger_source!=0);
        for(size_t p=0;p<model->part_count;p++){
            const IoMaterialPart *part=&model->parts[p];
            if((size_t)part->first_index+(size_t)part->index_count>(size_t)model->index_count || part->index_count>INT_MAX)return false;
            if(!bind_material_texture(r,part->base_texture,GL_TEXTURE1,r->has_base) ||
               !bind_material_texture(r,part->normal_texture,GL_TEXTURE2,r->has_normal) ||
               !bind_material_texture(r,part->metallic_roughness_texture,GL_TEXTURE3,r->has_mr))return false;
            glUniform1f(r->normal_scale,part->normal_scale);glUniform1f(r->metallic,part->metallic);glUniform1f(r->roughness,part->roughness);
            glDrawElementsInstanced(model->topology,(GLsizei)part->index_count,GL_UNSIGNED_INT,(void *)(uintptr_t)(part->first_index*sizeof(uint32_t)),(GLsizei)(end-start));
            r->last_model_draw_calls++;
            if(model->topology==GL_TRIANGLES)r->last_submitted_triangles+=(uint64_t)(part->index_count/3)*(uint64_t)(end-start);
        }
        start=end;
    }
    if(r->hud.game.enabled && r->hud.game.selected_item && r->stencil_bits>0){
        for(size_t i=0;i<frame->instance_count;i++)if((frame->ledger_source?frame->proposals[i].item_id:frame->instances[i].item_id)==r->hud.game.selected_item){
            RenderModel *model=get_model(r,frame->ledger_source?frame->proposals[i].model_id:frame->instances[i].model_id);if(!model)return false;
            instance_attributes(r,model,i,frame->ledger_source!=0);
            // Stamp visible selected geometry, then dilate its silhouette in screen pixels.
            glEnable(GL_STENCIL_TEST);glStencilFunc(GL_ALWAYS,1,0xff);glStencilOp(GL_KEEP,GL_KEEP,GL_REPLACE);
            glColorMask(GL_FALSE,GL_FALSE,GL_FALSE,GL_FALSE);glDepthMask(GL_FALSE);
            glDrawElementsInstanced(model->topology,model->index_count,GL_UNSIGNED_INT,0,1);
            glColorMask(GL_TRUE,GL_TRUE,GL_TRUE,GL_TRUE);
            glStencilMask(0);glStencilFunc(GL_NOTEQUAL,1,0xff);glStencilOp(GL_KEEP,GL_KEEP,GL_KEEP);
            glUniform1i(r->outline_mode_uniform,1);
            for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++)if(x||y){
                glUniform2f(r->outline_offset_uniform,4.f*x/r->width,4.f*y/r->height);
                glDrawElementsInstanced(model->topology,model->index_count,GL_UNSIGNED_INT,0,1);
            }
            glUniform1i(r->outline_mode_uniform,0);glUniform2f(r->outline_offset_uniform,0,0);
            glDepthMask(GL_TRUE);glStencilMask(0xff);glDisable(GL_STENCIL_TEST);
            break;
        }
    }
    if(r->hud.game.enabled && r->hud.game.projectile_count){
        unsigned int count=r->hud.game.projectile_count<4?r->hud.game.projectile_count:4;
        glUseProgram(r->effect_program);glBindVertexArray(r->effect_vao);glBindBuffer(GL_ARRAY_BUFFER,r->effect_vbo);
        glBufferSubData(GL_ARRAY_BUFFER,0,count*sizeof(IoProjectileView),r->hud.game.projectiles);
        r->last_upload_bytes+=count*sizeof(IoProjectileView);
        glUniformMatrix4fv(r->effect_matrix_uniform,1,GL_FALSE,frame->clip_from_world);
        const float *m=frame->clip_from_world;
        float pixels=0.5f*r->drawable_width*sqrtf(m[0]*m[0]+m[4]*m[4]+m[8]*m[8]);
        glUniform1f(r->effect_scale_uniform,pixels);
        glEnable(GL_PROGRAM_POINT_SIZE);glDepthMask(GL_FALSE);glDrawArrays(GL_POINTS,0,(GLsizei)count);
        glDepthMask(GL_TRUE);glDisable(GL_PROGRAM_POINT_SIZE);
    }
    glBindVertexArray(0);
    GLenum error=glGetError();
    if(error!=GL_NO_ERROR){fprintf(stderr,"OpenGL draw error: 0x%x\n",error);return false;}
    trim_textures(r);
    glActiveTexture(GL_TEXTURE0);
    return true;
}
