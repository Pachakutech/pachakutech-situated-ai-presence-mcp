/* Three buffers. A published index stays with the daemon until kind 4.
   acquire never blocks. No JetPack headers. */
#ifndef PRESENCE_ARGUS_POOL_H
#define PRESENCE_ARGUS_POOL_H

#define ARGUS_DROP_LINE "[argus] no free buffer; dropping"

struct ArgusPool;

struct ArgusPool *argus_pool_new(unsigned count);
void argus_pool_free(struct ArgusPool *pool);

/* Index to publish, or -1 when the sensor frame is dropped.
   *log_drop is 1 only on the first drop of a saturation. */
int argus_pool_acquire(struct ArgusPool *pool, int *log_drop);

/* Kind 4. An index that is not held is ignored.
   A release that frees a buffer clears the drop latch. */
void argus_pool_release(struct ArgusPool *pool, unsigned index);

#endif
