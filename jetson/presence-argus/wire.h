/* One little-endian datagram. Forty-four bytes.
   Magic is the bytes P A R G. */
#ifndef PRESENCE_ARGUS_WIRE_H
#define PRESENCE_ARGUS_WIRE_H

#include <stddef.h>
#include <stdint.h>

#define ARGUS_DATAGRAM_LEN 44
#define ARGUS_MAGIC 0x47524150u
#define ARGUS_VERSION 1u
#define ARGUS_KIND_STARTED 1u
#define ARGUS_KIND_FRAME 2u
#define ARGUS_KIND_YIELDED 3u
#define ARGUS_KIND_RELEASE 4u
#define ARGUS_KIND_YIELD_ACK 5u
#define ARGUS_YIELD_ACK 0xffffffffu
/* DRM_FORMAT_ABGR8888. Linear RGBA, one plane. */
#define ARGUS_DRM_ABGR8888 0x34324241u

struct ArgusFields {
    uint32_t kind;
    uint32_t width;
    uint32_t height;
    uint32_t stride;
    uint32_t drm_format;
    uint32_t index;
    uint32_t seq;
    uint64_t ts_ns;
};

int argus_encode(uint8_t out[ARGUS_DATAGRAM_LEN], const struct ArgusFields *fields);
int argus_decode(const uint8_t *in, size_t len, struct ArgusFields *fields);

#endif
