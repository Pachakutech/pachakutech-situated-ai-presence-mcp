/* Host pool test. No JetPack headers. alarm(2) so a blocked acquire fails the run. */
#include "pool.h"
#include "socket.h"
#include "wire.h"

#include <assert.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static void check_wire(void) {
    struct ArgusFields fields;
    struct ArgusFields back;
    uint8_t bytes[ARGUS_DATAGRAM_LEN];
    uint8_t bad[ARGUS_DATAGRAM_LEN];
    memset(&fields, 0, sizeof(fields));
    fields.kind = ARGUS_KIND_FRAME;
    fields.index = 2;
    fields.seq = 7;
    fields.ts_ns = 1000000000ull;
    fields.drm_format = ARGUS_DRM_ABGR8888;
    assert(argus_encode(bytes, &fields) == ARGUS_DATAGRAM_LEN);
    assert(ARGUS_DATAGRAM_LEN == 44);
    assert(bytes[0] == 'P' && bytes[1] == 'A' && bytes[2] == 'R' && bytes[3] == 'G');
    assert(argus_decode(bytes, 44, &back) == 1);
    assert(back.kind == ARGUS_KIND_FRAME);
    assert(back.index == 2 && back.seq == 7 && back.ts_ns == 1000000000ull);
    assert(back.drm_format == 0x34324241u);
    memcpy(bad, bytes, sizeof(bad));
    bad[0] = 0;
    assert(argus_decode(bad, 44, &back) == 0);
    assert(strcmp(ARGUS_DROP_LINE, "[argus] no free buffer; dropping") == 0);
}

static void check_pool(void) {
    struct ArgusPool *pool = argus_pool_new(3);
    int log = 0;
    assert(pool);
    assert(argus_pool_acquire(pool, &log) == 0 && log == 0);
    assert(argus_pool_acquire(pool, &log) == 1 && log == 0);
    assert(argus_pool_acquire(pool, &log) == 2 && log == 0);
    assert(argus_pool_acquire(pool, &log) == -1 && log == 1);
    log = 0;
    assert(argus_pool_acquire(pool, &log) == -1 && log == 0);
    argus_pool_release(pool, 1);
    log = 0;
    assert(argus_pool_acquire(pool, &log) == 1 && log == 0);
    assert(argus_pool_acquire(pool, &log) == -1 && log == 1);
    argus_pool_release(pool, 1);
    argus_pool_release(pool, 1);
    argus_pool_release(pool, 99);
    argus_pool_free(pool);
}

static void check_rights(void) {
    int sv[2];
    int pipes[3][2];
    int send_fds[3];
    int got[4];
    int nfds = 0;
    int i;
    uint8_t bytes[ARGUS_DATAGRAM_LEN];
    uint8_t back[ARGUS_DATAGRAM_LEN];
    struct ArgusFields fields;
    struct ArgusFields decoded;
    assert(socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, sv) == 0);
    memset(&fields, 0, sizeof(fields));
    fields.kind = ARGUS_KIND_STARTED;
    fields.width = 64;
    fields.height = 64;
    fields.stride = 256;
    fields.drm_format = ARGUS_DRM_ABGR8888;
    assert(argus_encode(bytes, &fields) == 44);
    for (i = 0; i < 3; i++) {
        assert(pipe(pipes[i]) == 0);
        send_fds[i] = pipes[i][1];
    }
    assert(argus_send_datagram(sv[0], bytes, send_fds, 3) == 0);
    assert(argus_recv_datagram(sv[1], back, got, 4, &nfds) == 1);
    assert(nfds == 3);
    assert(argus_decode(back, 44, &decoded) == 1);
    assert(decoded.drm_format == ARGUS_DRM_ABGR8888);
    assert(decoded.kind == ARGUS_KIND_STARTED);
    for (i = 0; i < 3; i++) {
        close(pipes[i][0]);
        close(pipes[i][1]);
        close(got[i]);
    }
    close(sv[0]);
    close(sv[1]);
}

int main(void) {
    alarm(2);
    check_wire();
    check_pool();
    check_rights();
    return 0;
}
