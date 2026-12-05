#include "wire.h"

#include <string.h>

static void put_u32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
    p[2] = (uint8_t)(v >> 16);
    p[3] = (uint8_t)(v >> 24);
}

static void put_u64(uint8_t *p, uint64_t v) {
    put_u32(p, (uint32_t)v);
    put_u32(p + 4, (uint32_t)(v >> 32));
}

static uint32_t get_u32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static uint64_t get_u64(const uint8_t *p) {
    return (uint64_t)get_u32(p) | ((uint64_t)get_u32(p + 4) << 32);
}

int argus_encode(uint8_t out[ARGUS_DATAGRAM_LEN], const struct ArgusFields *fields) {
    if (!out || !fields) {
        return -1;
    }
    memset(out, 0, ARGUS_DATAGRAM_LEN);
    put_u32(out + 0, ARGUS_MAGIC);
    put_u32(out + 4, ARGUS_VERSION);
    put_u32(out + 8, fields->kind);
    put_u32(out + 12, fields->width);
    put_u32(out + 16, fields->height);
    put_u32(out + 20, fields->stride);
    put_u32(out + 24, fields->drm_format);
    put_u32(out + 28, fields->index);
    put_u32(out + 32, fields->seq);
    put_u64(out + 36, fields->ts_ns);
    return ARGUS_DATAGRAM_LEN;
}

int argus_decode(const uint8_t *in, size_t len, struct ArgusFields *fields) {
    if (!in || !fields || len != ARGUS_DATAGRAM_LEN) {
        return 0;
    }
    if (get_u32(in + 0) != ARGUS_MAGIC || get_u32(in + 4) != ARGUS_VERSION) {
        return 0;
    }
    fields->kind = get_u32(in + 8);
    fields->width = get_u32(in + 12);
    fields->height = get_u32(in + 16);
    fields->stride = get_u32(in + 20);
    fields->drm_format = get_u32(in + 24);
    fields->index = get_u32(in + 28);
    fields->seq = get_u32(in + 32);
    fields->ts_ns = get_u64(in + 36);
    return 1;
}
