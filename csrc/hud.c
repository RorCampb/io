#include "hud.h"
#include <OpenGL/gl3.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

typedef struct HudVertex {float x,y,u,v;uint32_t mask[2];float color[4];} HudVertex;
enum { MAX_VERTICES=6*(8+8*(32+48+2)+2*HUD_LINE_COUNT*(HUD_LINE_LENGTH-1)+12*63+16*12+1024*(8+4)) };

static const char *vertex_source=
    "#version 410 core\n"
    "layout(location=0) in vec2 position; layout(location=1) in vec2 uv;\n"
    "layout(location=2) in uvec2 mask; layout(location=3) in vec4 color;\n"
    "uniform vec2 viewport; out vec2 glyph_uv; flat out uvec2 glyph_mask; out vec4 ink;\n"
    "void main(){gl_Position=vec4(position.x*2.0/viewport.x-1.0,1.0-position.y*2.0/viewport.y,0,1);\n"
    "glyph_uv=uv;glyph_mask=mask;ink=color;}\n";
static const char *fragment_source=
    "#version 410 core\n"
    "in vec2 glyph_uv; flat in uvec2 glyph_mask; in vec4 ink; out vec4 color;\n"
    "void main(){ivec2 p=clamp(ivec2(floor(glyph_uv*vec2(5,7))),ivec2(0),ivec2(4,6));\n"
    "uint bit=uint(p.y*5+p.x); uint bits=bit<32u?glyph_mask.x:glyph_mask.y;\n"
    "if(((bits>>(bit%32u))&1u)==0u)discard;color=ink;}\n";

static GLuint compile(GLenum type,const char *source){
    GLuint shader=glCreateShader(type);glShaderSource(shader,1,&source,NULL);glCompileShader(shader);
    GLint ok=0;glGetShaderiv(shader,GL_COMPILE_STATUS,&ok);
    if(!ok){char log[2048];glGetShaderInfoLog(shader,sizeof(log),NULL,log);
        fprintf(stderr,"HUD shader: %s\n",log);glDeleteShader(shader);return 0;}
    return shader;
}

void hud_reset(Hud *h){
    h->sampling=false;h->measured=false;h->worker=false;h->dirty=true;h->sample_frames=0;
}
void hud_set_game(Hud *h,const IoGameView *game){
    if(memcmp(&h->game,game,sizeof(*game))!=0){h->game=*game;h->dirty=true;}
}
bool hud_contains_point(const Hud *h,float x,float y){
    float panel=fminf(500.f,(float)h->width*0.48f),font=panel/(64.f*6.f+12.f);
    unsigned int rows=h->game.line_count<12?h->game.line_count:12;
    return h->game.enabled && rows && x>=12.f && x<=12.f+panel && y>=12.f && y<=12.f+(rows*12.f+10.f)*font;
}
bool hud_init(Hud *h){
    *h=(Hud){0};hud_reset(h);
    GLuint vertex=compile(GL_VERTEX_SHADER,vertex_source),fragment=compile(GL_FRAGMENT_SHADER,fragment_source);
    if(!vertex||!fragment){if(vertex)glDeleteShader(vertex);if(fragment)glDeleteShader(fragment);return false;}
    h->program=glCreateProgram();glAttachShader(h->program,vertex);glAttachShader(h->program,fragment);
    glLinkProgram(h->program);glDeleteShader(vertex);glDeleteShader(fragment);
    GLint ok=0;glGetProgramiv(h->program,GL_LINK_STATUS,&ok);
    if(!ok){char log[2048];glGetProgramInfoLog(h->program,sizeof(log),NULL,log);
        fprintf(stderr,"HUD link: %s\n",log);hud_destroy(h);return false;}
    h->viewport_uniform=glGetUniformLocation(h->program,"viewport");
    glGenVertexArrays(1,&h->vao);glBindVertexArray(h->vao);
    glGenBuffers(1,&h->vbo);glBindBuffer(GL_ARRAY_BUFFER,h->vbo);
    glBufferData(GL_ARRAY_BUFFER,sizeof(HudVertex)*MAX_VERTICES,NULL,GL_DYNAMIC_DRAW);
    glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,sizeof(HudVertex),(void *)offsetof(HudVertex,x));
    glEnableVertexAttribArray(1);glVertexAttribPointer(1,2,GL_FLOAT,GL_FALSE,sizeof(HudVertex),(void *)offsetof(HudVertex,u));
    glEnableVertexAttribArray(2);glVertexAttribIPointer(2,2,GL_UNSIGNED_INT,sizeof(HudVertex),(void *)offsetof(HudVertex,mask));
    glEnableVertexAttribArray(3);glVertexAttribPointer(3,4,GL_FLOAT,GL_FALSE,sizeof(HudVertex),(void *)offsetof(HudVertex,color));
    glBindVertexArray(0);glBindBuffer(GL_ARRAY_BUFFER,0);
    if(glGetError()!=GL_NO_ERROR){hud_destroy(h);return false;}
    return true;
}
void hud_destroy(Hud *h){
    glDeleteBuffers(1,&h->vbo);glDeleteVertexArrays(1,&h->vao);
    if(h->program)glDeleteProgram(h->program);
    *h=(Hud){0};
}
void hud_presented(Hud *h,double now,const IoWorkerStats *worker){
    if(!isfinite(now))return;
    bool threaded=worker!=NULL;
    uint64_t tick=worker?worker->tick:0;
    if(!h->sampling || now<=h->sample_start || threaded!=h->worker || tick<h->start_tick){
        h->sample_start=now;h->sample_frames=0;h->start_tick=tick;
        h->sampling=true;h->worker=threaded;h->measured=false;h->dirty=true;
        if(worker)h->stats=*worker;
        return;
    }
    h->sample_frames++;
    double elapsed=now-h->sample_start;
    if(elapsed>=0.25){
        h->fps=(double)h->sample_frames/elapsed;
        h->simulation_hz=(double)(tick-h->start_tick)/elapsed;
        if(worker)h->stats=*worker;
        h->measured=true;h->dirty=true;
        h->sample_start=now;h->sample_frames=0;h->start_tick=tick;
    }
}
void hud_lines(const Hud *h,char lines[HUD_LINE_COUNT][HUD_LINE_LENGTH]){
    char fps[16]="--",updates[16]="--";
    if(h->measured)snprintf(fps,sizeof(fps),"%.0f",h->fps);
    if(!h->worker)strcpy(updates,"SYNC");
    else if(h->stats.status!=1)strcpy(updates,"STOPPED");
    else if(h->measured)snprintf(updates,sizeof(updates),"%.0f",h->simulation_hz);
    snprintf(lines[0],HUD_LINE_LENGTH,"%s FPS   %s UPS",fps,updates);
}

// Five-bit rows, top to bottom. No external font, atlas, or text dependency.
static void glyph(char c,uint32_t mask[2]){
    /* The bitmap face is uppercase, but authored dialogue may use mixed case. */
    if(c>='a' && c<='z')c=(char)(c-'a'+'A');
    static const unsigned char digits[10][7]={
        {14,17,19,21,25,17,14},{4,12,4,4,4,4,14},{14,17,1,2,4,8,31},
        {30,1,1,14,1,1,30},{2,6,10,18,31,2,2},{31,16,16,30,1,1,30},
        {14,16,16,30,17,17,14},{31,1,2,4,8,8,8},{14,17,17,14,17,17,14},
        {14,17,17,15,1,1,14}};
    static const unsigned char letters[26][7]={
        {14,17,17,31,17,17,17},{30,17,17,30,17,17,30},{14,17,16,16,16,17,14},
        {30,17,17,17,17,17,30},{31,16,16,30,16,16,31},{31,16,16,30,16,16,16},
        {14,17,16,23,17,17,15},{17,17,17,31,17,17,17},{14,4,4,4,4,4,14},
        {7,2,2,2,2,18,12},{17,18,20,24,20,18,17},{16,16,16,16,16,16,31},
        {17,27,21,21,17,17,17},{17,25,21,19,17,17,17},{14,17,17,17,17,17,14},
        {30,17,17,30,16,16,16},{14,17,17,17,21,18,13},{30,17,17,30,20,18,17},
        {15,16,16,14,1,1,30},{31,4,4,4,4,4,4},{17,17,17,17,17,17,14},
        {17,17,17,17,17,10,4},{17,17,17,21,21,21,10},{17,17,10,4,10,17,17},
        {17,17,10,4,4,4,4},{31,1,2,4,8,16,31}};
    unsigned char punctuation[7]={0};const unsigned char *rows=punctuation;
    if(c>='0'&&c<='9')rows=digits[c-'0'];
    else if(c>='A'&&c<='Z')rows=letters[c-'A'];
    else if(c=='.')punctuation[6]=4;
    else if(c=='-')punctuation[3]=14;
    else if(c=='+'){punctuation[2]=4;punctuation[3]=14;punctuation[4]=4;}
    else if(c==','){punctuation[5]=4;punctuation[6]=8;}
    else if(c=='\'' || c=='"'){
        punctuation[0]=punctuation[1]=c=='\''?4:10;
    }
    else if(c==':' || c==';'){
        punctuation[2]=punctuation[5]=4;
        if(c==';')punctuation[6]=8;
    }
    else if(c=='!'){for(int row=0;row<4;row++)punctuation[row]=4;punctuation[6]=4;}
    else if(c=='?'){
        const unsigned char rows[7]={14,17,1,2,4,0,4};memcpy(punctuation,rows,7);
    }
    else if(c=='/'){
        const unsigned char rows[7]={1,2,2,4,8,8,16};memcpy(punctuation,rows,7);
    }
    else if(c=='%'){
        const unsigned char rows[7]={17,2,2,4,8,8,17};memcpy(punctuation,rows,7);
    }
    else if(c=='(' || c==')'){
        const unsigned char left[7]={2,4,8,8,8,4,2},right[7]={8,4,2,2,2,4,8};
        memcpy(punctuation,c=='('?left:right,7);
    }
    else if(c=='[' || c==']'){
        punctuation[0]=punctuation[6]=14;
        for(int row=1;row<6;row++)punctuation[row]=c=='['?8:2;
    }
    mask[0]=mask[1]=0;
    for(unsigned int y=0;y<7;y++)for(unsigned int x=0;x<5;x++)if(rows[y]&(1u<<(4-x))){
        unsigned int bit=y*5+x;mask[bit/32]|=1u<<(bit%32);
    }
}
static void quad(HudVertex *v,int *count,float x,float y,float w,float height,const uint32_t mask[2],const float color[4]){
    const float uv[6][2]={{0,0},{1,0},{1,1},{0,0},{1,1},{0,1}};
    for(int i=0;i<6;i++){
        v[*count]=(HudVertex){.x=x+uv[i][0]*w,.y=y+uv[i][1]*height,.u=uv[i][0],.v=uv[i][1]};
        memcpy(v[*count].mask,mask,2*sizeof(uint32_t));memcpy(v[*count].color,color,4*sizeof(float));(*count)++;
    }
}
bool hud_draw(Hud *h,int width,int height){
    if(width<=0||height<=0)return false;
    h->last_upload_bytes=0;
    GLint program,vao,buffer;glGetIntegerv(GL_CURRENT_PROGRAM,&program);
    glGetIntegerv(GL_VERTEX_ARRAY_BINDING,&vao);glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&buffer);
    GLboolean depth=glIsEnabled(GL_DEPTH_TEST),blend=glIsEnabled(GL_BLEND);
    GLint src_rgb,dst_rgb,src_alpha,dst_alpha;
    glGetIntegerv(GL_BLEND_SRC_RGB,&src_rgb);glGetIntegerv(GL_BLEND_DST_RGB,&dst_rgb);
    glGetIntegerv(GL_BLEND_SRC_ALPHA,&src_alpha);glGetIntegerv(GL_BLEND_DST_ALPHA,&dst_alpha);
    glUseProgram(h->program);glBindVertexArray(h->vao);glBindBuffer(GL_ARRAY_BUFFER,h->vbo);
    glUniform2f(h->viewport_uniform,(float)width,(float)height);
    if(h->dirty||h->width!=width||h->height!=height){
        HudVertex vertices[MAX_VERTICES];int count=0;char lines[HUD_LINE_COUNT][HUD_LINE_LENGTH];hud_lines(h,lines);
        const float scale=width<300?1.f:1.5f;
        const float x=fmaxf(4.f,width-12.f-(float)strlen(lines[0])*6.f*scale);
        const uint32_t full[2]={UINT32_MAX,7};const float bg[4]={0.025f,0.04f,0.05f,0.90f};
        const float white[4]={0.94f,0.97f,1.f,1.f},yellow[4]={1.f,0.83f,0.2f,1.f};
        if(h->game.aim_crosshair){
            float cx=h->game.aim_x,cy=h->game.aim_y;
            quad(vertices,&count,cx-7.f,cy-1.f,14.f,2.f,full,white);
            quad(vertices,&count,cx-1.f,cy-7.f,2.f,14.f,full,white);
        }
        // Captions are ordered by speech, then proximity. Drop obscured tags.
        struct CaptionRect {float x,y,w,h;} placed[8];
        unsigned int used=0;
        const float mint[4]={0.58f,0.91f,0.80f,1.f};
        for(unsigned int i=0;i<h->game.caption_count && i<8;i++){
            const IoWorldCaption *c=&h->game.captions[i];
            if(!isfinite(c->x)||!isfinite(c->y))continue;
            size_t a=strnlen(c->title,sizeof(c->title)),b=strnlen(c->text,sizeof(c->text));
            float font=c->speaking?1.7f:1.3f;
            float w=(float)(a>b?a:b)*6.f*font+14.f,box=21.f*font+6.f;
            float left=fminf(width-w-3.f,fmaxf(3.f,c->x-w*.5f)),top=c->y-box-5.f;
            if(top<2.f||left<0.f||top>height||c->x<0.f||c->x>width)continue;
            if((h->game.line_count && top<90.f && left<515.f)||(top<28.f&&left+w>x))continue;
            bool overlap=false;
            for(unsigned int j=0;j<used;j++){
                struct CaptionRect r=placed[j];
                if(left<r.x+r.w+3.f&&left+w+3.f>r.x&&top<r.y+r.h+3.f&&top+box+3.f>r.y)overlap=true;
            }
            if(overlap)continue;
            placed[used++]=(struct CaptionRect){left,top,w,box};
            const float *accent=c->speaking?yellow:mint;
            quad(vertices,&count,left,top,w,box,full,bg);
            quad(vertices,&count,c->x-1.f,top+box,2.f,5.f,full,accent);
            for(int row=0;row<2;row++){
                const char *line=row?c->text:c->title;
                size_t n=row?b:a;
                float start=left+(w-((float)n*6.f-1.f)*font)*.5f;
                for(size_t j=0;j<n;j++){
                    uint32_t bits[2];glyph(line[j],bits);
                    quad(vertices,&count,start+(float)j*6.f*font,top+4.f+row*11.f*font,
                         5.f*font,7.f*font,bits,row?white:accent);
                }
            }
        }
        for(unsigned int i=0;i<h->game.meter_count && i<1024;i++){
            const IoWorldMeter *m=&h->game.meters[i];
            if(!isfinite(m->x)||!isfinite(m->y)||!isfinite(m->value)||!isfinite(m->width)||m->width<5.f ||
                m->x<0.f||m->x>width||m->y+m->width*.22f<0.f||m->y>height)continue;
            float value=fminf(1.f,fmaxf(0.f,m->value)),left=m->x-m->width*.5f;
            float unit=m->width/60.f;
            float ink[4]={0,0,0,1};
            for(int c=0;c<3;c++)ink[c]=isfinite(m->color[c])?fminf(1.f,fmaxf(0.f,m->color[c])):1.f;
            const float track[4]={0.17f,0.22f,0.25f,1.f};
            quad(vertices,&count,left,m->y,m->width,13.f*unit,full,bg);
            char kind=strstr(m->label,"ATTENTION")?'A':m->label[0];
            char text[9];snprintf(text,sizeof(text),"%c %.0f%%",kind,value*100.f);
            for(size_t j=0;j<strlen(text)&&m->width>=60.f;j++){
                uint32_t bits[2];glyph(text[j],bits);
                quad(vertices,&count,left+(3.f+j*6.f)*unit,m->y+unit,5.f*unit,7.f*unit,bits,white);
            }
            quad(vertices,&count,left+3.f*unit,m->y+9.f*unit,54.f*unit,3.f*unit,full,track);
            quad(vertices,&count,left+3.f*unit,m->y+9.f*unit,54.f*unit*value,3.f*unit,full,ink);
        }
        for(unsigned int i=0;i<h->game.damage_count && i<16;i++){
            IoDamageText hit=h->game.damage[i];
            if(!isfinite(hit.x)||!isfinite(hit.y)||!isfinite(hit.alpha)||hit.alpha<=0.f)continue;
            char text[13];snprintf(text,sizeof(text),"-%u",hit.amount);
            float font=2.2f,color[4]={1.f,0.65f,0.22f,fminf(1.f,hit.alpha)};
            float start=hit.x-(float)strlen(text)*3.f*font;
            for(size_t j=0;j<strlen(text);j++){
                uint32_t bits[2];glyph(text[j],bits);
                quad(vertices,&count,start+(float)j*6.f*font,hit.y,5.f*font,7.f*font,bits,color);
            }
        }
        // A light one-pixel shadow keeps the digits legible over bright sky.
        const float shadow[4]={.035f,.045f,.05f,.68f};
        for(size_t i=0;lines[0][i];i++){
            uint32_t bits[2];glyph(lines[0][i],bits);
            float left=x+(float)i*6.f*scale;
            quad(vertices,&count,left+1.f,13.f,5.f*scale,7.f*scale,bits,shadow);
            quad(vertices,&count,left,12.f,5.f*scale,7.f*scale,bits,white);
        }
        if(h->game.enabled && h->game.line_count){
            unsigned int rows=h->game.line_count<12?h->game.line_count:12;
            float panel=fminf(500.f,(float)width*0.48f),font=panel/(64.f*6.f+12.f);
            quad(vertices,&count,12.f,12.f,panel,((float)rows*12.f+10.f)*font,full,bg);
            for(unsigned int row=0;row<rows;row++)for(unsigned int col=0;col<63 && h->game.lines[row][col];col++){
                uint32_t bits[2];glyph(h->game.lines[row][col],bits);
                quad(vertices,&count,12.f+6.f*font+(float)col*6.f*font,12.f+5.f*font+(float)row*12.f*font,
                    5.f*font,7.f*font,bits,row==0?yellow:white);
            }
        }
        glBufferSubData(GL_ARRAY_BUFFER,0,(GLsizeiptr)(count*sizeof(HudVertex)),vertices);
        h->last_upload_bytes=(size_t)count*sizeof(HudVertex);h->vertices=count;
        h->dirty=false;h->width=width;h->height=height;
    }
    glDisable(GL_DEPTH_TEST);glEnable(GL_BLEND);glBlendFunc(GL_SRC_ALPHA,GL_ONE_MINUS_SRC_ALPHA);
    glDrawArrays(GL_TRIANGLES,0,h->vertices);
    if(depth)glEnable(GL_DEPTH_TEST);else glDisable(GL_DEPTH_TEST);
    if(!blend)glDisable(GL_BLEND);
    glBlendFuncSeparate((GLenum)src_rgb,(GLenum)dst_rgb,(GLenum)src_alpha,(GLenum)dst_alpha);
    glUseProgram((GLuint)program);glBindVertexArray((GLuint)vao);glBindBuffer(GL_ARRAY_BUFFER,(GLuint)buffer);
    return glGetError()==GL_NO_ERROR;
}

bool hud_draw_elements(Hud *h,int width,int height,const HudElement *elements,size_t length){
    if(width<=0||height<=0)return false;
    HudVertex vertices[MAX_VERTICES];int count=0;
    const uint32_t full[2]={UINT32_MAX,7};
    for(size_t i=0;i<length;i++){
        const HudElement *e=&elements[i];
        size_t chars=strnlen(e->text,sizeof(e->text));
        if(count+(int)(chars?chars:1)*6>MAX_VERTICES)return false;
        if(!chars)quad(vertices,&count,e->x,e->y,e->w,e->h,full,e->color);
        for(size_t c=0;c<chars;c++){
            uint32_t mask[2];glyph(e->text[c],mask);
            quad(vertices,&count,e->x+c*6*e->scale,e->y,5*e->scale,7*e->scale,mask,e->color);
        }
    }
    GLint buffer;glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&buffer);
    glBindBuffer(GL_ARRAY_BUFFER,h->vbo);
    glBufferSubData(GL_ARRAY_BUFFER,0,count*sizeof(HudVertex),vertices);
    glBindBuffer(GL_ARRAY_BUFFER,(GLuint)buffer);
    h->vertices=count;h->width=width;h->height=height;h->dirty=false;
    return hud_draw(h,width,height);
}
