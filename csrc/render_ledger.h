#ifndef IO_RENDER_LEDGER_H
#define IO_RENDER_LEDGER_H
#include "io.h"
#include "dynamic_buffer.h"

typedef struct LedgerRecord {
    float matrix[16], color[4];
    uint32_t joint[4];
} LedgerRecord;

typedef struct LedgerEntry { uint64_t id, version; } LedgerEntry;
typedef struct RenderLedger {
    uint64_t source, revision;
    LedgerEntry *entries;
    LedgerRecord *records;
    unsigned char *dirty;
    size_t count, capacity;
    size_t *map;
    size_t map_capacity;
    uint32_t *draw_slots;
    size_t draw_capacity;
    DynamicBuffer records_gpu, draw_gpu;
    unsigned int texture;
} RenderLedger;

bool render_ledger_init(RenderLedger *ledger, size_t max_texels);
void render_ledger_destroy(RenderLedger *ledger);
/* Applies the proposal and returns upload bytes. Failure invalidates the ledger. */
bool render_ledger_sync(RenderLedger *ledger, const IoFrame *frame, bool has_base, size_t *uploaded);
#endif
