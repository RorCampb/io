#include "render_ledger.h"
#include <OpenGL/gl3.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>

_Static_assert(sizeof(LedgerRecord)==96, "shader ledger record layout");

static size_t hash_id(uint64_t id) {
    id ^= id >> 30; id *= UINT64_C(0xbf58476d1ce4e5b9);
    id ^= id >> 27; id *= UINT64_C(0x94d049bb133111eb);
    return (size_t)(id ^ (id >> 31));
}
static void invalidate(RenderLedger *l) {
    l->source=0; l->revision=0; l->count=0;
    if(l->map)memset(l->map,0,l->map_capacity*sizeof(*l->map));
}
static bool reserve(RenderLedger *l,size_t needed) {
    if(needed<=l->capacity)return true;
    size_t cap=l->capacity?l->capacity:1024;
    while(cap<needed){if(cap>SIZE_MAX/2)return false;cap*=2;}
    if(cap>SIZE_MAX/sizeof(LedgerRecord) || cap>UINT32_MAX)return false;
    LedgerEntry *entries=realloc(l->entries,cap*sizeof(*entries));if(!entries)return false;l->entries=entries;
    LedgerRecord *records=realloc(l->records,cap*sizeof(*records));if(!records)return false;l->records=records;
    unsigned char *dirty=realloc(l->dirty,cap);if(!dirty)return false;l->dirty=dirty;
    memset(l->dirty+l->capacity,0,cap-l->capacity);l->capacity=cap;
    return true;
}
static bool rehash(RenderLedger *l,size_t needed) {
    size_t cap=l->map_capacity?l->map_capacity:2048;
    while(needed>cap/2){if(cap>SIZE_MAX/2)return false;cap*=2;}
    if(cap==l->map_capacity)return true;
    size_t *map=calloc(cap,sizeof(*map));if(!map)return false;
    for(size_t i=0;i<l->count;i++){
        size_t at=hash_id(l->entries[i].id)&(cap-1);
        while(map[at])at=(at+1)&(cap-1);
        map[at]=i+1;
    }
    free(l->map);l->map=map;l->map_capacity=cap;return true;
}
bool render_ledger_init(RenderLedger *l,size_t max_texels) {
    *l=(RenderLedger){0};
    if(max_texels<6 || max_texels/6>SIZE_MAX/sizeof(LedgerRecord))return false;
    if(!dynamic_buffer_init(&l->records_gpu,GL_TEXTURE_BUFFER,1024*sizeof(LedgerRecord),max_texels/6*sizeof(LedgerRecord)) ||
       !dynamic_buffer_init(&l->draw_gpu,GL_ARRAY_BUFFER,1024*sizeof(uint32_t),PTRDIFF_MAX)){
        render_ledger_destroy(l);return false;
    }
    glGenTextures(1,&l->texture);
    if(!l->texture || glGetError()!=GL_NO_ERROR){render_ledger_destroy(l);return false;}
    LedgerRecord zero={0};
    if(!dynamic_buffer_upload(&l->records_gpu,&zero,1,sizeof(zero))){render_ledger_destroy(l);return false;}
    glActiveTexture(GL_TEXTURE4);glBindTexture(GL_TEXTURE_BUFFER,l->texture);
    glTexBuffer(GL_TEXTURE_BUFFER,GL_RGBA32UI,l->records_gpu.id);
    if(glGetError()!=GL_NO_ERROR){render_ledger_destroy(l);return false;}
    glActiveTexture(GL_TEXTURE0);
    return true;
}
void render_ledger_destroy(RenderLedger *l) {
    dynamic_buffer_destroy(&l->records_gpu);dynamic_buffer_destroy(&l->draw_gpu);
    if(l->texture)glDeleteTextures(1,&l->texture);
    free(l->entries);free(l->records);free(l->dirty);free(l->map);free(l->draw_slots);
    *l=(RenderLedger){0};
}
bool render_ledger_sync(RenderLedger *l,const IoFrame *frame,bool has_base,size_t *uploaded) {
    *uploaded=0;
    if(!frame->ledger_source || (frame->instance_count && (!frame->instances || !frame->proposals)) ||
       frame->instance_count>l->records_gpu.limit/sizeof(LedgerRecord))return false;
    if(l->source!=frame->ledger_source)invalidate(l);
    if(frame->instance_count>l->draw_capacity){
        if(frame->instance_count>SIZE_MAX/sizeof(*l->draw_slots))goto fail;
        uint32_t *slots=realloc(l->draw_slots,frame->instance_count*sizeof(*slots));
        if(!slots)goto fail;l->draw_slots=slots;l->draw_capacity=frame->instance_count;
    }
    const IoInstanceUpdates *updates=&frame->instance_updates;
    IoInstancePatch patch=updates->main;
    bool reuse=has_base && updates->base_serial==l->revision &&
        updates->world==l->source && frame->instance_count==l->draw_gpu.used/sizeof(uint32_t) &&
        patch.first<=frame->instance_count && patch.count<=frame->instance_count-patch.first;
    size_t first=reuse?patch.first:0;
    size_t end_index=reuse?first+patch.count:frame->instance_count;
    bool slots_changed=!reuse;
    if(reuse && !patch.count)return true;
    for(size_t i=first;i<end_index;i++){
        const IoRenderProposal *proposal=&frame->proposals[i];
        if(!proposal->item_id || !proposal->version)goto fail;
        if(!rehash(l,l->count+1))goto fail;
        size_t at=hash_id(proposal->item_id)&(l->map_capacity-1);
        while(l->map[at] && l->entries[l->map[at]-1].id!=proposal->item_id)at=(at+1)&(l->map_capacity-1);
        size_t slot;
        if(l->map[at])slot=l->map[at]-1;
        else {
            slot=l->count;
            if(slot>=l->records_gpu.limit/sizeof(LedgerRecord)){
                /* Previously seen, now invisible records exhausted storage. Rebuild
                   from this complete proposal rather than failing the frame. */
                invalidate(l);
                return render_ledger_sync(l,frame,false,uploaded);
            }
            if(!reserve(l,slot+1))goto fail;
            l->count++;l->map[at]=slot+1;
            l->entries[slot]=(LedgerEntry){.id=proposal->item_id,.version=0};
        }
        if(l->entries[slot].version!=proposal->version){
            const IoInstance *in=&frame->instances[i];
            if(in->item_id!=proposal->item_id || in->version!=proposal->version || in->model_id!=proposal->model_id)goto fail;
            LedgerRecord *out=&l->records[slot];
            memcpy(out->matrix,in->transform,sizeof(out->matrix));
            memcpy(out->color,in->color,sizeof(in->color));out->color[3]=0;
            out->joint[0]=in->joint_offset;out->joint[1]=out->joint[2]=out->joint[3]=0;
            l->entries[slot].version=proposal->version;l->dirty[slot]=1;
        }
        if(reuse && l->draw_slots[i]!=slot)slots_changed=true;
        l->draw_slots[i]=(uint32_t)slot;
    }
    DynamicBuffer *b=&l->records_gpu;
    size_t bytes=l->count*sizeof(LedgerRecord);
    if(bytes>b->capacity){
        if(!dynamic_buffer_upload(b,l->records,l->count,sizeof(LedgerRecord)))goto fail;
        *uploaded+=bytes;memset(l->dirty,0,l->count);
    }else if(bytes){
        glBindBuffer(GL_TEXTURE_BUFFER,b->id);
        /* Coalesce nearby updates to avoid one GL call per moving item. */
        size_t i=0;
        while(i<l->count){
            while(i<l->count && !l->dirty[i])i++;
            if(i==l->count)break;
            size_t start=i,end=i+1;i++;
            while(i<l->count){
                if(l->dirty[i]){end=i+1;i++;continue;}
                size_t next=i;while(next<l->count && !l->dirty[next] && next-i<8)next++;
                if(next<l->count && l->dirty[next]){i=next;continue;}
                break;
            }
            size_t n=(end-start)*sizeof(LedgerRecord);
            glBufferSubData(GL_TEXTURE_BUFFER,(GLintptr)(start*sizeof(LedgerRecord)),(GLsizeiptr)n,l->records+start);
            if(glGetError()!=GL_NO_ERROR)goto fail;
            *uploaded+=n;b->uploaded_bytes+=n;b->uploads++;
            memset(l->dirty+start,0,end-start);i=end;
        }
        b->used=bytes;if(bytes>b->peak_used)b->peak_used=bytes;
    }
    if(slots_changed){
        if(!dynamic_buffer_upload(&l->draw_gpu,l->draw_slots,frame->instance_count,sizeof(uint32_t)))goto fail;
        *uploaded+=l->draw_gpu.used;
    }
    if(bytes){
        glActiveTexture(GL_TEXTURE4);glBindTexture(GL_TEXTURE_BUFFER,l->texture);
        glTexBuffer(GL_TEXTURE_BUFFER,GL_RGBA32UI,b->id);
        if(glGetError()!=GL_NO_ERROR)goto fail;
    }
    l->source=frame->ledger_source;
    return true;
fail:
    invalidate(l);return false;
}
