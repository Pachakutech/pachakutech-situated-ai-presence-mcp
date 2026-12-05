#include "pool.h"

#include <stdlib.h>

struct ArgusPool {
    unsigned count;
    unsigned char held[32];
    int saturated;
};

struct ArgusPool *argus_pool_new(unsigned count) {
    struct ArgusPool *pool;
    if (count == 0 || count > 32) {
        return 0;
    }
    pool = (struct ArgusPool *)calloc(1, sizeof(*pool));
    if (!pool) {
        return 0;
    }
    pool->count = count;
    return pool;
}

void argus_pool_free(struct ArgusPool *pool) {
    free(pool);
}

int argus_pool_acquire(struct ArgusPool *pool, int *log_drop) {
    unsigned i;
    if (log_drop) {
        *log_drop = 0;
    }
    if (!pool) {
        return -1;
    }
    for (i = 0; i < pool->count; i++) {
        if (!pool->held[i]) {
            pool->held[i] = 1;
            return (int)i;
        }
    }
    if (!pool->saturated) {
        pool->saturated = 1;
        if (log_drop) {
            *log_drop = 1;
        }
    }
    return -1;
}

void argus_pool_release(struct ArgusPool *pool, unsigned index) {
    if (!pool || index >= pool->count) {
        return;
    }
    if (!pool->held[index]) {
        return;
    }
    pool->held[index] = 0;
    pool->saturated = 0;
}
