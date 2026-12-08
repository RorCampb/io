#include "renderer.h"
#include <OpenGL/gl3.h>
#include <SDL2/SDL.h>
#include <stdio.h>
#include <stdlib.h>
#include <limits.h>
#include <math.h>

_Static_assert(sizeof(IoLight)==16*sizeof(float), "IoLight must match four RGBA32F texels");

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
    "uniform bool vegetation;uniform samplerBuffer grass_grid;uniform vec4 grass_mapping;uniform float wind_phase;\n"
    "uniform vec2 outline_offset;\n"
    "uniform mat4 clip_from_world;\n"
    "out vec3 surface_color; out vec3 world_position; out vec3 world_normal; out vec3 surface_emission; out vec2 surface_uv;\n"
    "mat4 joint(uint i,uint joint_offset){ int at=int((joint_offset+i)*4u); return mat4(texelFetch(joint_matrices,at),\n"
    " texelFetch(joint_matrices,at+1),texelFetch(joint_matrices,at+2),texelFetch(joint_matrices,at+3)); }\n"
    "void main(){ mat4 model=legacy_model; vec3 color=legacy_color; uint joint_offset=legacy_joint_offset;\n"
    " if(ledger_mode){int at=int(ledger_slot)*6; model=mat4(uintBitsToFloat(texelFetch(ledger_records,at)),uintBitsToFloat(texelFetch(ledger_records,at+1)),uintBitsToFloat(texelFetch(ledger_records,at+2)),uintBitsToFloat(texelFetch(ledger_records,at+3))); color=uintBitsToFloat(texelFetch(ledger_records,at+4).xyz); joint_offset=texelFetch(ledger_records,at+5).x;}\n"
    " mat4 skin=mat4(1.0);\n"
    " if(dot(weights,vec4(1.0))>0.0) skin=weights.x*joint(joints.x,joint_offset)+weights.y*joint(joints.y,joint_offset)+weights.z*joint(joints.z,joint_offset)+weights.w*joint(joints.w,joint_offset);\n"
    " mat4 transform=model*skin; vec4 p=transform*vec4(position,1.0);\n"
    " if(vegetation){vec3 root=(model*vec4(uv.x,uv.y,0.0,1.0)).xyz;float flex=material_color.a;\n"
    " vec2 cluster=floor(root.xy/4.0);float wave=sin(wind_phase+dot(cluster,vec2(0.37,0.21)));\n"
    " p.xy+=flex*flex*vec2(0.12,0.045)*wave;\n"
    " vec2 push=vec2(0);float sink=0.0;if(grass_mapping.w>0.0){ivec2 cell=ivec2(floor((root.xy-grass_mapping.xy)/grass_mapping.z));int side=int(grass_mapping.w);\n"
    " if(all(greaterThanEqual(cell,ivec2(0)))&&all(lessThan(cell,ivec2(side)))){vec4 h=texelFetch(grass_grid,cell.y*side+cell.x);\n"
    " for(int j=0;j<int(h.y);j++){vec4 object=texelFetch(grass_grid,int(h.x)+j);vec2 delta=root.xy-object.xy;float d=length(delta);\n"
    " if(d<object.w&&abs(root.z-object.z)<2.5){float amount=(1.0-d/object.w)*flex*flex;vec2 away=d>0.001?delta/d:vec2(1,0);push+=away*amount*0.65;sink=max(sink,amount*0.18);}}}}\n"
    " float push_length=length(push);if(push_length>0.65)push*=0.65/push_length;p.xy+=push;p.z-=sink;}\n"
    " world_position=p.xyz;\n"
    " world_normal=vec3(0.0);\n"
    " if(dot(normal,normal)>0.0) world_normal=normalize(transpose(inverse(mat3(transform)))*normal);\n"
    " gl_Position=clip_from_world*p; gl_Position.xy+=outline_offset*gl_Position.w; surface_color=color*material_color.rgb; surface_emission=emission; surface_uv=uv; }\n";
static const char *solid_fragment_source =
    "#version 410 core\n"
    "in vec3 surface_color; in vec3 world_position; in vec3 world_normal; in vec3 surface_emission; in vec2 surface_uv; out vec4 output_color;\n"
    "uniform bool outline_mode;\n"
    "uniform sampler2D base_map,normal_map,mr_map; uniform bool has_base,has_normal,has_mr;\n"
    "uniform float normal_strength,roughness_factor,metallic_factor;\n"
    "uniform samplerBuffer light_data; uniform int light_count; uniform vec3 ambient_light;\n"
    "uniform usamplerBuffer light_tiles;uniform ivec2 light_tile_size;uniform vec4 light_viewport;\n"
    "uniform vec3 lighting_view_target;uniform vec4 lighting_view_forward_convergence;\n"
    "uniform sampler2DShadow shadow_map; uniform mat4 shadow_matrix; uniform int shadow_light;\n"
    "void main(){ if(outline_mode){output_color=vec4(1.0,0.86,0.12,1.0);return;} vec3 face_normal=-cross(dFdx(world_position),dFdy(world_position));\n"
    " vec3 n=normalize(dot(world_normal,world_normal)>0.000001 ? world_normal : face_normal);\n"
    " if(has_normal){vec3 p1=dFdx(world_position),p2=dFdy(world_position);vec2 t1=dFdx(surface_uv),t2=dFdy(surface_uv);\n"
    " float det=t1.x*t2.y-t1.y*t2.x;vec3 t=(p1*t2.y-p2*t1.y)*sign(det),b=(p2*t1.x-p1*t2.x)*sign(det); if(abs(det)>1e-12 && dot(t,t)>1e-12 && dot(b,b)>1e-12){\n"
    " vec3 map=texture(normal_map,surface_uv).xyz*2.0-1.0; map.xy*=normal_strength;n=normalize(normalize(t)*map.x+normalize(b)*map.y+n*map.z);}}\n"
    " vec3 base=surface_color*(has_base?texture(base_map,surface_uv).rgb:vec3(1.0));\n"
    " vec3 ambient=ambient_light;vec3 linear_color=surface_emission;\n"
    " vec4 material_sample=has_mr?texture(mr_map,surface_uv):vec4(1.0);\n"
    " float rough=clamp(material_sample.g*roughness_factor,0.04,1.0);float metal=clamp(material_sample.b*metallic_factor,0.0,1.0);\n"
    " int first=0,count=light_count;if(light_tile_size.x>0){vec2 pos=gl_FragCoord.xy*light_viewport.xy/light_viewport.zw;\n"
    " ivec2 tile=clamp(ivec2(pos.x/64.0,(light_viewport.y-pos.y)/64.0),ivec2(0),light_tile_size-ivec2(1));\n"
    " int header=(tile.y*light_tile_size.x+tile.x)*2;first=int(texelFetch(light_tiles,header).x);count=int(texelFetch(light_tiles,header+1).x);}\n"
    " for(int j=0;j<count;j++){int i=light_tile_size.x>0?int(texelFetch(light_tiles,first+j).x):j;int at=i*4;vec4 p=texelFetch(light_data,at),d=texelFetch(light_data,at+1),c=texelFetch(light_data,at+2),cone=texelFetch(light_data,at+3);\n"
    " if(d.w>2.5){vec3 v=world_position-p.xyz;vec3 t=2.0*cross(d.xyz,v);\n"
    " vec3 edge=cone.xyz-abs(v+cone.w*t+cross(d.xyz,t));\n"
    " ambient=mix(ambient,c.rgb,smoothstep(0.0,c.w,min(edge.x,min(edge.y,edge.z))));continue;}\n"
    " vec3 l;float attenuation=1.0;if(d.w<0.5){l=normalize(d.xyz);}else{vec3 delta=p.xyz-world_position;float dist=length(delta);\n"
    " if(dist>=p.w)continue;l=dist>0.00001?delta/dist:n;float falloff=1.0-dist/p.w;attenuation=falloff*falloff;\n"
    " if(d.w>1.5)attenuation*=smoothstep(cone.y,cone.x,dot(-l,normalize(d.xyz)));}\n"
    " float diffuse=max(dot(n,l),0.0);vec3 energy=c.rgb*c.w*attenuation;\n"
    " if(i==shadow_light){vec4 q=shadow_matrix*vec4(world_position,1.0);vec3 s=q.xyz/q.w*0.5+0.5;\n"
    " if(all(greaterThanEqual(s,vec3(0))) && all(lessThanEqual(s,vec3(1)))){vec2 t=1.0/vec2(textureSize(shadow_map,0));float visibility=0.0;\n"
    " for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++)visibility+=texture(shadow_map,vec3(s.xy+vec2(x,y)*t,s.z-0.0008));energy*=visibility/9.0;}}\n"
    " linear_color+=base*diffuse*energy;\n"
    " if(rough<1.0){vec3 eye=normalize(lighting_view_forward_convergence.xyz-lighting_view_forward_convergence.w*(world_position-lighting_view_target));\n"
    " float spec=pow(max(dot(reflect(-l,n),eye),0.0),mix(128.0,2.0,rough));\n"
    " linear_color+=mix(vec3(0.04),base,metal)*spec*(1.0-rough)*0.5*energy;} }\n"
    " output_color=vec4(pow(clamp(linear_color+base*ambient,0.0,1.0),vec3(1.0/2.2)),1.0); }\n";

static const char *shadow_vertex_source =
    "#version 410 core\n"
    "layout(location=0) in vec3 position;layout(location=1) in mat4 model;\n"
    "layout(location=9) in uvec4 joints;layout(location=10) in vec4 weights;layout(location=11) in uint joint_offset;\n"
    "uniform mat4 shadow_matrix;uniform samplerBuffer joint_matrices;\n"
    "mat4 joint(uint i){int at=int((joint_offset+i)*4u);return mat4(texelFetch(joint_matrices,at),texelFetch(joint_matrices,at+1),texelFetch(joint_matrices,at+2),texelFetch(joint_matrices,at+3));}\n"
    "void main(){mat4 skin=mat4(1);if(dot(weights,vec4(1))>0.0)skin=weights.x*joint(joints.x)+weights.y*joint(joints.y)+weights.z*joint(joints.z)+weights.w*joint(joints.w);\n"
    "gl_Position=shadow_matrix*model*skin*vec4(position,1);}\n";
static const char *shadow_fragment_source = "#version 410 core\nvoid main(){}\n";

static const char *effect_vertex_source=
    "#version 410 core\nlayout(location=0) in vec3 position;layout(location=1) in float radius;\n"
    "uniform mat4 clip_from_world;uniform float pixel_scale;\n"
    "void main(){gl_Position=clip_from_world*vec4(position,1);gl_PointSize=clamp(2.0*radius*pixel_scale/max(gl_Position.w,0.000001),4.0,128.0);}\n";
static const char *effect_fragment_source=
    "#version 410 core\nuniform float glow;out vec4 output_color;void main(){float r=length(gl_PointCoord*2.0-1.0);\n"
    "if(glow>0.0){float d=r*r;vec3 core=vec3(1.3,1.53,1.68)*exp(-58.0*d);\n"
    "vec3 halo=vec3(0.26,0.72,1.0)*(0.47*exp(-12.0*d)+0.23*exp(-3.8*d));\n"
    "output_color=vec4((core+halo)*glow*(1.0-smoothstep(0.62,1.0,r)),0.0);return;}\n"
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
    r->lights_uniform=glGetUniformLocation(r->solid_program,"light_data");
    r->light_count_uniform=glGetUniformLocation(r->solid_program,"light_count");
    r->ambient_uniform=glGetUniformLocation(r->solid_program,"ambient_light");
    r->light_tile_sampler_uniform=glGetUniformLocation(r->solid_program,"light_tiles");
    r->light_tile_size_uniform=glGetUniformLocation(r->solid_program,"light_tile_size");
    r->light_viewport_uniform=glGetUniformLocation(r->solid_program,"light_viewport");
    r->lighting_target_uniform=glGetUniformLocation(r->solid_program,"lighting_view_target");
    r->lighting_forward_uniform=glGetUniformLocation(r->solid_program,"lighting_view_forward_convergence");
    r->vegetation_uniform=glGetUniformLocation(r->solid_program,"vegetation");
    r->grass_grid_uniform=glGetUniformLocation(r->solid_program,"grass_grid");
    r->grass_mapping_uniform=glGetUniformLocation(r->solid_program,"grass_mapping");
    r->wind_uniform=glGetUniformLocation(r->solid_program,"wind_phase");
    r->shadow_matrix_uniform=glGetUniformLocation(r->solid_program,"shadow_matrix");
    r->shadow_sampler_uniform=glGetUniformLocation(r->solid_program,"shadow_map");
    r->shadow_index_uniform=glGetUniformLocation(r->solid_program,"shadow_light");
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
    GLuint shadow_vertex=compile_shader(GL_VERTEX_SHADER,shadow_vertex_source);
    GLuint shadow_fragment=compile_shader(GL_FRAGMENT_SHADER,shadow_fragment_source);
    if(!shadow_vertex||!shadow_fragment){
        if(shadow_vertex)glDeleteShader(shadow_vertex);
        if(shadow_fragment)glDeleteShader(shadow_fragment);
        renderer_destroy(r);return false;
    }
    r->shadow_program=glCreateProgram();
    glAttachShader(r->shadow_program,shadow_vertex);glAttachShader(r->shadow_program,shadow_fragment);
    glLinkProgram(r->shadow_program);glDeleteShader(shadow_vertex);glDeleteShader(shadow_fragment);
    glGetProgramiv(r->shadow_program,GL_LINK_STATUS,&ok);
    if(!ok){char log[4096];glGetProgramInfoLog(r->shadow_program,sizeof(log),NULL,log);fprintf(stderr,"Shadow shader link failed: %s\n",log);renderer_destroy(r);return false;}
    r->depth_matrix_uniform=glGetUniformLocation(r->shadow_program,"shadow_matrix");
    r->depth_joints_uniform=glGetUniformLocation(r->shadow_program,"joint_matrices");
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
    r->effect_glow_uniform=glGetUniformLocation(r->effect_program,"glow");
    glGenVertexArrays(1,&r->effect_vao);glBindVertexArray(r->effect_vao);
    glGenBuffers(1,&r->effect_vbo);glBindBuffer(GL_ARRAY_BUFFER,r->effect_vbo);
    glBufferData(GL_ARRAY_BUFFER,4*sizeof(IoProjectileView),NULL,GL_DYNAMIC_DRAW);
    glEnableVertexAttribArray(0);glVertexAttribPointer(0,3,GL_FLOAT,GL_FALSE,sizeof(IoProjectileView),(void *)offsetof(IoProjectileView,position));
    glEnableVertexAttribArray(1);glVertexAttribPointer(1,1,GL_FLOAT,GL_FALSE,sizeof(IoProjectileView),(void *)offsetof(IoProjectileView,radius));
    glBindVertexArray(0);
    glGetIntegerv(GL_MAX_TEXTURE_BUFFER_SIZE,&r->max_joint_matrices);
    r->max_lights=r->max_joint_matrices/4;
    if(r->max_joint_matrices<=0 || !render_ledger_init(&r->ledger,(size_t)r->max_joint_matrices)){renderer_destroy(r);return false;}
    r->max_joint_matrices/=4;
    if(r->max_joint_matrices<=0 ||
       !dynamic_buffer_init(&r->instances,GL_ARRAY_BUFFER,1024*sizeof(IoInstance),PTRDIFF_MAX) ||
       !dynamic_buffer_init(&r->grid,GL_ARRAY_BUFFER,1024*sizeof(IoVec3),PTRDIFF_MAX) ||
       !dynamic_buffer_init(&r->joints,GL_TEXTURE_BUFFER,4096*16*sizeof(float),
                            (size_t)r->max_joint_matrices*16*sizeof(float)) ||
       !dynamic_buffer_init(&r->lights,GL_TEXTURE_BUFFER,64*sizeof(IoLight),
                            (size_t)r->max_lights*sizeof(IoLight)) ||
       !dynamic_buffer_init(&r->light_tiles,GL_TEXTURE_BUFFER,1024*sizeof(uint32_t),
                            (size_t)r->max_lights*4*sizeof(uint32_t)) ||
       !dynamic_buffer_init(&r->grass_grid,GL_TEXTURE_BUFFER,1024*4*sizeof(float),
                            (size_t)r->max_lights*4*4*sizeof(float)) ||
       !dynamic_buffer_init(&r->shadow_instances,GL_ARRAY_BUFFER,1024*sizeof(IoInstance),PTRDIFF_MAX) ||
       !dynamic_buffer_init(&r->shadow_joints,GL_TEXTURE_BUFFER,4096*16*sizeof(float),
                            (size_t)r->max_joint_matrices*16*sizeof(float))){
        renderer_destroy(r);return false;
    }
    glGenTextures(1,&r->joint_texture);
    glGenTextures(1,&r->light_texture);
    glGenTextures(1,&r->light_tile_texture);
    glGenTextures(1,&r->grass_texture);
    glGenTextures(1,&r->shadow_joint_texture);
    glGenTextures(1,&r->shadow_texture);
    glActiveTexture(GL_TEXTURE6);glBindTexture(GL_TEXTURE_2D,r->shadow_texture);
    const float far_depth=1.f;
    glTexImage2D(GL_TEXTURE_2D,0,GL_DEPTH_COMPONENT24,1,1,0,GL_DEPTH_COMPONENT,GL_FLOAT,&far_depth);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,GL_CLAMP_TO_BORDER);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_BORDER);
    const float border[4]={1,1,1,1};glTexParameterfv(GL_TEXTURE_2D,GL_TEXTURE_BORDER_COLOR,border);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_COMPARE_MODE,GL_COMPARE_REF_TO_TEXTURE);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_COMPARE_FUNC,GL_LEQUAL);
    glActiveTexture(GL_TEXTURE0);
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
    dynamic_buffer_report(&r->lights,"lights");
    dynamic_buffer_report(&r->light_tiles,"light tiles");
    dynamic_buffer_report(&r->grass_grid,"grass interactions");
    dynamic_buffer_report(&r->shadow_instances,"shadow instances");
    dynamic_buffer_report(&r->shadow_joints,"shadow joints");
    dynamic_buffer_report(&r->ledger.records_gpu,"ledger records");
    dynamic_buffer_report(&r->ledger.draw_gpu,"ledger draw slots");
    dynamic_buffer_destroy(&r->instances);dynamic_buffer_destroy(&r->grid);
    dynamic_buffer_destroy(&r->joints);dynamic_buffer_destroy(&r->lights);dynamic_buffer_destroy(&r->light_tiles);dynamic_buffer_destroy(&r->grass_grid);
    dynamic_buffer_destroy(&r->shadow_instances);dynamic_buffer_destroy(&r->shadow_joints);
    glDeleteTextures(1,&r->joint_texture);glDeleteTextures(1,&r->light_texture);glDeleteTextures(1,&r->light_tile_texture);glDeleteTextures(1,&r->grass_texture);glDeleteTextures(1,&r->white_texture);
    glDeleteTextures(1,&r->shadow_texture);glDeleteTextures(1,&r->shadow_joint_texture);
    glDeleteFramebuffers(1,&r->shadow_fbo);if(r->shadow_program)glDeleteProgram(r->shadow_program);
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
                     .parts=source.parts,.part_count=source.part_count,.vegetation=source.vegetation!=0};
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
static void direct_instance_attributes(RenderModel *model,GLuint buffer,size_t start){
    glBindVertexArray(model->vao);glBindBuffer(GL_ARRAY_BUFFER,buffer);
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
static void instance_attributes(Renderer *r,RenderModel *model,size_t start,bool ledger){
    if(ledger){
        glBindVertexArray(model->vao);glBindBuffer(GL_ARRAY_BUFFER,r->ledger.draw_gpu.id);
        for(GLuint i=1;i<=5;i++)glDisableVertexAttribArray(i);
        glDisableVertexAttribArray(11);
        glEnableVertexAttribArray(13);glVertexAttribDivisor(13,1);
        glVertexAttribIPointer(13,1,GL_UNSIGNED_INT,sizeof(uint32_t),(void *)(start*sizeof(uint32_t)));
        return;
    }
    direct_instance_attributes(model,r->instances.id,start);
}
static bool draw_shadow(Renderer *r,const IoFrame *frame){
    GLint old_draw=0,old_read=0,viewport[4];
    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING,&old_draw);
    glGetIntegerv(GL_READ_FRAMEBUFFER_BINDING,&old_read);
    glGetIntegerv(GL_VIEWPORT,viewport);
    if(!r->shadow_fbo){
        glActiveTexture(GL_TEXTURE6);glBindTexture(GL_TEXTURE_2D,r->shadow_texture);
        glTexImage2D(GL_TEXTURE_2D,0,GL_DEPTH_COMPONENT24,IO_DIRECTIONAL_SHADOW_MAP_SIZE,IO_DIRECTIONAL_SHADOW_MAP_SIZE,0,GL_DEPTH_COMPONENT,GL_FLOAT,NULL);
        glGenFramebuffers(1,&r->shadow_fbo);glBindFramebuffer(GL_FRAMEBUFFER,r->shadow_fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER,GL_DEPTH_ATTACHMENT,GL_TEXTURE_2D,r->shadow_texture,0);
        glDrawBuffer(GL_NONE);glReadBuffer(GL_NONE);
        if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE){
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER,(GLuint)old_draw);glBindFramebuffer(GL_READ_FRAMEBUFFER,(GLuint)old_read);
            fprintf(stderr,"Cannot create directional shadow framebuffer\n");return false;
        }
    } else glBindFramebuffer(GL_FRAMEBUFFER,r->shadow_fbo);
    glViewport(0,0,IO_DIRECTIONAL_SHADOW_MAP_SIZE,IO_DIRECTIONAL_SHADOW_MAP_SIZE);glDepthMask(GL_TRUE);glClear(GL_DEPTH_BUFFER_BIT);
    glEnable(GL_POLYGON_OFFSET_FILL);glPolygonOffset(1.5f,3.f);
    glUseProgram(r->shadow_program);
    glUniformMatrix4fv(r->depth_matrix_uniform,1,GL_FALSE,frame->shadow_clip_from_world);
    glActiveTexture(GL_TEXTURE0);glBindTexture(GL_TEXTURE_BUFFER,r->shadow_joint_texture);
    glUniform1i(r->depth_joints_uniform,0);
    bool ok=true;
    for(size_t start=0;start<frame->shadow_instance_count;){
        uint32_t id=frame->shadow_instances[start].model_id;size_t end=start+1;
        while(end<frame->shadow_instance_count && frame->shadow_instances[end].model_id==id)end++;
        RenderModel *model=get_model(r,id);if(!model){ok=false;break;}
        direct_instance_attributes(model,r->shadow_instances.id,start);
        glDrawElementsInstanced(model->topology,model->index_count,GL_UNSIGNED_INT,0,(GLsizei)(end-start));
        r->last_shadow_draw_calls++;
        if(model->topology==GL_TRIANGLES)r->last_shadow_triangles+=(uint64_t)(model->index_count/3)*(uint64_t)(end-start);
        start=end;
    }
    glDisable(GL_POLYGON_OFFSET_FILL);
    glBindFramebuffer(GL_DRAW_FRAMEBUFFER,(GLuint)old_draw);glBindFramebuffer(GL_READ_FRAMEBUFFER,(GLuint)old_read);
    glViewport(viewport[0],viewport[1],viewport[2],viewport[3]);
    if(glGetError()!=GL_NO_ERROR)ok=false;
    return ok;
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
// A new camera or a missed frame can always recover from the complete array.
// Large changes use the normal orphaning path so prior draws can finish.
static bool upload_instances(DynamicBuffer *buffer,const IoInstance *records,size_t count,
                             bool has_base,IoInstancePatch patch,size_t *uploaded) {
    const size_t stride=sizeof(IoInstance);
    if(count>buffer->limit/stride || (count && !records))return false;
    size_t bytes=count*stride;
    if(!has_base || bytes!=buffer->used || patch.first>count ||
       patch.count>count-patch.first || patch.count>count/2){
        if(!dynamic_buffer_upload(buffer,records,count,stride))return false;
        *uploaded=bytes;
        return true;
    }
    *uploaded=patch.count*stride;
    if(!patch.count)return true;
    glBindBuffer(buffer->target,buffer->id);
    glBufferSubData(buffer->target,(GLintptr)(patch.first*stride),(GLsizeiptr)*uploaded,records+patch.first);
    if(glGetError()!=GL_NO_ERROR)return false;
    buffer->uploads++;
    buffer->uploaded_bytes+=*uploaded;
    return true;
}

bool renderer_draw(Renderer *r,const IoFrame *frame) {
    // A complete visible set can exceed the texture-buffer limit on some GPUs.
    // The direct stream already contains everything needed to draw it.
    IoFrame direct;
    if(frame->ledger_source && frame->instance_count>r->ledger.records_gpu.limit/sizeof(LedgerRecord)){
        direct=*frame;
        direct.ledger_source=0;
        frame=&direct;
    }
    r->last_upload_bytes=0;
    r->last_instance_upload_bytes=0;r->last_joint_upload_bytes=0;r->last_grid_upload_bytes=0;
    r->last_light_upload_bytes=0;r->last_shadow_upload_bytes=0;
    r->last_model_draw_calls=0;r->last_submitted_triangles=0;
    r->last_shadow_draw_calls=0;r->last_shadow_triangles=0;
    if(frame->joint_count>(size_t)r->max_joint_matrices)return false;
    if(frame->light_count>(size_t)r->max_lights || frame->light_count>INT_MAX ||
       (frame->light_count && !frame->lights))return false;
    bool tiled=frame->light_tile_columns && frame->light_tile_rows && frame->light_tiles &&
        frame->light_tile_words<=r->light_tiles.limit/sizeof(uint32_t) &&
        (size_t)frame->light_tile_columns<=SIZE_MAX/frame->light_tile_rows/2 &&
        frame->light_tile_words>=(size_t)frame->light_tile_columns*frame->light_tile_rows*2 &&
        frame->light_tile_columns<=INT_MAX && frame->light_tile_rows<=INT_MAX &&
        frame->light_viewport[0]>0 && frame->light_viewport[1]>0;
    bool grass=frame->grass_grid && frame->grass_grid_count>=1024 &&
        frame->grass_grid_count<=r->grass_grid.limit/(4*sizeof(float)) &&
        frame->grass_grid_mapping[2]>0 && frame->grass_grid_mapping[3]==32.f;
    bool shadows=frame->shadow_light_index>=0 && (size_t)frame->shadow_light_index<frame->light_count;
    if(shadows && frame->lights[frame->shadow_light_index].direction_type[3]!=0.f)return false;
    if(shadows && (frame->shadow_instance_count>INT_MAX || frame->shadow_joint_count>(size_t)r->max_joint_matrices ||
       (frame->shadow_instance_count && !frame->shadow_instances) ||
       (frame->shadow_joint_count && !frame->shadow_joint_matrices)))return false;
    if(frame->instance_count>INT_MAX||frame->grid_vertex_count>INT_MAX)return false;
    if(!update_textures(r,frame))return false;
    const IoInstanceUpdates *updates=&frame->instance_updates;
    bool same_source=r->frame_uploaded && updates->world==r->frame_world && frame->ledger_source==r->frame_source;
    bool changed=!same_source || frame->serial!=r->frame_serial;
    if(changed){
        r->frame_uploaded=false;
        const float identity[16]={1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1};
        const IoLight no_light={0};
        const uint32_t no_tile=0;
        const float no_grass[4]={0,0,0,0};
        bool has_base=same_source && updates->world && updates->base_serial &&
                      updates->base_serial==r->frame_serial;
        size_t instance_bytes=0,shadow_bytes=0;
        if((frame->ledger_source ? !render_ledger_sync(&r->ledger,frame,has_base,&instance_bytes) :
             !upload_instances(&r->instances,frame->instances,frame->instance_count,has_base,updates->main,&instance_bytes)) ||
           !dynamic_buffer_upload(&r->grid,frame->grid,frame->grid_vertex_count,sizeof(IoVec3)) ||
           !dynamic_buffer_upload(&r->joints,frame->joint_count?frame->joint_matrices:identity,
                                  frame->joint_count?frame->joint_count:1,16*sizeof(float)) ||
           !dynamic_buffer_upload(&r->lights,frame->light_count?frame->lights:&no_light,
                                  frame->light_count?frame->light_count:1,sizeof(IoLight)) ||
           !dynamic_buffer_upload(&r->light_tiles,tiled?frame->light_tiles:&no_tile,
                                  tiled?frame->light_tile_words:1,sizeof(uint32_t)) ||
           !dynamic_buffer_upload(&r->grass_grid,grass?frame->grass_grid:no_grass,
                                  grass?frame->grass_grid_count:1,4*sizeof(float))){
            fprintf(stderr,"Frame streaming upload rejected or failed\n");return false;
        }
        glActiveTexture(GL_TEXTURE0);glBindTexture(GL_TEXTURE_BUFFER,r->joint_texture);
        glTexBuffer(GL_TEXTURE_BUFFER,GL_RGBA32F,r->joints.id);
        glActiveTexture(GL_TEXTURE5);glBindTexture(GL_TEXTURE_BUFFER,r->light_texture);
        glTexBuffer(GL_TEXTURE_BUFFER,GL_RGBA32F,r->lights.id);
        glActiveTexture(GL_TEXTURE7);glBindTexture(GL_TEXTURE_BUFFER,r->light_tile_texture);
        glTexBuffer(GL_TEXTURE_BUFFER,GL_R32UI,r->light_tiles.id);
        glActiveTexture(GL_TEXTURE8);glBindTexture(GL_TEXTURE_BUFFER,r->grass_texture);
        glTexBuffer(GL_TEXTURE_BUFFER,GL_RGBA32F,r->grass_grid.id);
        if(glGetError()!=GL_NO_ERROR)return false;
        if(shadows){
            if(!upload_instances(&r->shadow_instances,frame->shadow_instances,frame->shadow_instance_count,
                                 has_base && r->shadow_valid,updates->shadow,&shadow_bytes) ||
               !dynamic_buffer_upload(&r->shadow_joints,frame->shadow_joint_count?frame->shadow_joint_matrices:identity,
                                      frame->shadow_joint_count?frame->shadow_joint_count:1,16*sizeof(float)))return false;
            glActiveTexture(GL_TEXTURE0);glBindTexture(GL_TEXTURE_BUFFER,r->shadow_joint_texture);
            glTexBuffer(GL_TEXTURE_BUFFER,GL_RGBA32F,r->shadow_joints.id);
            if(glGetError()!=GL_NO_ERROR)return false;
        }
        r->last_instance_upload_bytes=instance_bytes;
        r->last_upload_bytes=r->last_instance_upload_bytes+r->grid.used+r->joints.used+r->lights.used+r->light_tiles.used+r->grass_grid.used;
        r->last_light_upload_bytes=r->lights.used+r->light_tiles.used;
        if(shadows){
            r->last_shadow_upload_bytes=shadow_bytes+r->shadow_joints.used;
            r->last_upload_bytes+=r->last_shadow_upload_bytes;
        }
        r->last_grid_upload_bytes=r->grid.used;
        r->last_joint_upload_bytes=r->joints.used;
        r->frame_serial=frame->serial;
        r->frame_source=frame->ledger_source;
        r->frame_world=updates->world;
        if(frame->ledger_source)r->ledger.revision=frame->serial;
        r->frame_uploaded=true;
    }
    if(shadows && (changed || !r->shadow_valid)){
        r->shadow_valid=false;
        if(!draw_shadow(r,frame)){r->frame_uploaded=false;return false;}
        r->shadow_valid=true;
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
    glActiveTexture(GL_TEXTURE5);glBindTexture(GL_TEXTURE_BUFFER,r->light_texture);
    glUniform1i(r->lights_uniform,5);glUniform1i(r->light_count_uniform,(GLint)frame->light_count);
    glActiveTexture(GL_TEXTURE7);glBindTexture(GL_TEXTURE_BUFFER,r->light_tile_texture);
    glUniform1i(r->light_tile_sampler_uniform,7);
    glUniform2i(r->light_tile_size_uniform,tiled?(GLint)frame->light_tile_columns:0,tiled?(GLint)frame->light_tile_rows:0);
    glUniform4f(r->light_viewport_uniform,frame->light_viewport[0],frame->light_viewport[1],(float)r->drawable_width,(float)r->drawable_height);
    glActiveTexture(GL_TEXTURE8);glBindTexture(GL_TEXTURE_BUFFER,r->grass_texture);
    glUniform1i(r->grass_grid_uniform,8);
    if(grass)glUniform4fv(r->grass_mapping_uniform,1,frame->grass_grid_mapping);
    else glUniform4f(r->grass_mapping_uniform,0,0,1,0);
    glUniform1f(r->wind_uniform,(float)fmod(r->texture_now*1.2,6.283185307179586));
    glUniform3fv(r->ambient_uniform,1,frame->ambient_light);
    glUniform3fv(r->lighting_target_uniform,1,frame->lighting_view_target);
    glUniform4fv(r->lighting_forward_uniform,1,frame->lighting_view_forward_convergence);
    glActiveTexture(GL_TEXTURE6);glBindTexture(GL_TEXTURE_2D,r->shadow_texture);
    glUniform1i(r->shadow_sampler_uniform,6);
    glUniform1i(r->shadow_index_uniform,shadows?frame->shadow_light_index:-1);
    glUniformMatrix4fv(r->shadow_matrix_uniform,1,GL_FALSE,frame->shadow_clip_from_world);
    glUniform1i(r->ledger_uniform,4);glUniform1i(r->ledger_mode_uniform,frame->ledger_source!=0);
    glActiveTexture(GL_TEXTURE4);
    glBindTexture(GL_TEXTURE_BUFFER,r->ledger.texture);
    glUniform1i(r->base_sampler,1);glUniform1i(r->normal_sampler,2);glUniform1i(r->mr_sampler,3);
    glUniformMatrix4fv(r->solid_matrix_uniform,1,GL_FALSE,frame->clip_from_world);
    glUniform2f(r->outline_offset_uniform,0,0);glUniform1i(r->outline_mode_uniform,0);
    // Model materials are opaque and the solid shader always outputs alpha 1.
    // Blending here adds work to overlapping surfaces; later passes need it.
    glDisable(GL_BLEND);
    for(size_t start=0;start<frame->instance_count;){
        uint32_t id=frame->ledger_source?frame->proposals[start].model_id:frame->instances[start].model_id;
        size_t end=start+1;
        while(end<frame->instance_count&&(frame->ledger_source?frame->proposals[end].model_id:frame->instances[end].model_id)==id)end++;
        RenderModel *model=get_model(r,id);
        if(!model){fprintf(stderr,"Missing render model %u\n",id);return false;}
        glUniform1i(r->vegetation_uniform,model->vegetation);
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
    glEnable(GL_BLEND);
    if(r->hud.game.enabled && r->hud.game.selected_item && r->stencil_bits>0){
        for(size_t i=0;i<frame->instance_count;i++)if((frame->ledger_source?frame->proposals[i].item_id:frame->instances[i].item_id)==r->hud.game.selected_item){
            RenderModel *model=get_model(r,frame->ledger_source?frame->proposals[i].model_id:frame->instances[i].model_id);if(!model)return false;
            glUniform1i(r->vegetation_uniform,model->vegetation);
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
    // The palm emitter is appended after scene lights. Its glow is independent
    // of the HUD, respects depth and adds no opaque surface to the scene.
    const IoLight *last=frame->light_count ? &frame->lights[frame->light_count-1] : NULL;
    float glow=last && last->direction_type[3]==1.f ? last->cone[3] : 0.f;
    unsigned int count=r->hud.game.enabled ? r->hud.game.projectile_count : 0;
    if(count>4)count=4;
    if(count || glow>0.f){
        glUseProgram(r->effect_program);glBindVertexArray(r->effect_vao);glBindBuffer(GL_ARRAY_BUFFER,r->effect_vbo);
        glUniformMatrix4fv(r->effect_matrix_uniform,1,GL_FALSE,frame->clip_from_world);
        const float *m=frame->clip_from_world;
        float pixels=0.5f*r->drawable_width*sqrtf(m[0]*m[0]+m[4]*m[4]+m[8]*m[8]);
        glUniform1f(r->effect_scale_uniform,pixels);
        glEnable(GL_PROGRAM_POINT_SIZE);glDepthMask(GL_FALSE);
        if(count){
            glUniform1f(r->effect_glow_uniform,0.f);
            glBufferSubData(GL_ARRAY_BUFFER,0,count*sizeof(IoProjectileView),r->hud.game.projectiles);
            r->last_upload_bytes+=count*sizeof(IoProjectileView);
            glDrawArrays(GL_POINTS,0,(GLsizei)count);
        }
        if(glow>0.f){
            const float *p=last->position_range;
            IoProjectileView orb={{p[0],p[1],p[2]},.26f};
            glBufferSubData(GL_ARRAY_BUFFER,0,sizeof(orb),&orb);
            r->last_upload_bytes+=sizeof(orb);
            glUniform1f(r->effect_glow_uniform,glow);
            glBlendFunc(GL_ONE,GL_ONE);
            glDrawArrays(GL_POINTS,0,1);
            glBlendFunc(GL_SRC_ALPHA,GL_ONE_MINUS_SRC_ALPHA);
        }
        glDepthMask(GL_TRUE);glDisable(GL_PROGRAM_POINT_SIZE);
    }
    glBindVertexArray(0);
    GLenum error=glGetError();
    if(error!=GL_NO_ERROR){fprintf(stderr,"OpenGL draw error: 0x%x\n",error);return false;}
    trim_textures(r);
    glActiveTexture(GL_TEXTURE0);
    return true;
}
