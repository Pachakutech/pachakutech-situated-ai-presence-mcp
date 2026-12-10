# Leases and handles on the time-rectified bus

*Design note. Proposal only: nothing here is implemented or run. It is written against `daemon/` and `docs/plans/greet_the_jetsons.md` on `master`. Facts taken from the code or plans are marked **[code]** or **[plan]**; the rest is design. Prompted by the question of how a model should reach buffers that rotate under it.*

## 1. The problem

A model (the sidecar, an image encoder, a text reader) needs pixels or signals that come from buffers the producer keeps recycling. Giving the model a pointer to a buffer fails in four ways:

1. **Reuse:** the producer writes the slot again while the model still reads it (torn read).
2. **Starvation:** the model holds a slot so long the producer has none free and drops frames.
3. **Staleness:** the model answers about a frame that is seconds old and nobody can tell.
4. **Teardown:** the buffer is destroyed (hide, yield, device loss) while a consumer still points at it.

The fix is the usual one: consumers hold **names and short leases**, never buffers, and the owner of the pool decides when a slot may be rewritten.

## 2. What the code and plans already do

- **[plan, G2]** A peer owns a pool of three dma-buf slots. Kind `1` births the pool (three fds), kind `2` publishes one finished and synced slot (`index`, `seq`, `ts_ns`), kind `4` returns a slot the GPU has finished or a frame the mailbox never sampled, kind `3`/`5` is the yield and its ack. The peer writes only a free slot, and when none is free it drops the sensor frame and never waits.
- **[code]** The USB camera has the same shape: three `VIDIOC_EXPBUF` buffers; `Frame(index)` through a one-deep channel; a full channel means an immediate `QBUF`; `note_webcam_frame` keeps one index current and retires the previous; `flush_webcam_retire` returns it **after the present fence**.
- **[plan, J3]** A kind `2` older than `ARGUS_FRAME_TTL` (500 ms) clears the current index. **[code]** `TextMemory` offers a reading for `MAX_AGE` (8 s). **[plan]** ACE snapshots carry `sampledNs`, `ttlMs` (8000) and a tombstone on hide.
- **[plan, J2]** A frame is published only after `NvBufSurfTransform` completed and `NvBufSurfaceSyncForDevice` ran, so "published" already means "safe for the device to read".
- **[code]** Heat, the patch atlas and the appearance sampling all read the imported desktop and webcam images **inside the present loop's command buffer**.

So the daemon already has a one-consumer lease: the present loop. Its lease is "from `note_*_frame` until the present fence", and it returns the slot with kind `4` or `QBUF`. What is missing is a *name* for it, a generation check, and a way for **other** consumers to take part without breaking it.

## 3. Two tiers

### Tier 1: bus buffers (dma-bufs, producer-owned pool)
- **Lessee: the present loop only.** Everything that reads a bus buffer on the GPU (heat, patch atlas, appearance, and any later derive pass) is recorded into the same command buffer and shares that one lease.
- The wire protocol is **unchanged**. Kinds `1` to `5` mean exactly what the plan says. The broker below lives in the daemon and decides when kind `4` is sent.

### Tier 2: derived products (daemon-owned, fixed format)
- Examples: the heat `CellField`, crops written into the atlas or a crop ring, the word book, small input tensors for models, encoded crops for the sidecar's HTTP request.
- **Lessees: any number of consumers**, each holding short leases on immutable or ring-slotted products.
- These are cheap to rotate, because the daemon chose their format and size, and they are not tied to the camera driver or the Argus pool.

**Rule: a model never leases a Tier 1 buffer.** The present loop derives what the model needs into Tier 2 during the frame it already leases. The model works on the derived product for as long as it likes. This is what keeps a slow model from starving the camera.

## 4. The handle

A handle is a small `Copy` value with no fd and no pointer. It names a version of a slot.

```text
Handle {
  kind:        FrameBus | CellField | CropRing | WordBook | ...   // which table
  slot:        u16                    // index into that table
  generation:  u32                    // increments every time the slot is rewritten or the table is reset
  seq:         u64                    // producer's counter (kind 2 seq, engine frame, read seq)
  sampled_ns:  u64                    // CLOCK_MONOTONIC of the content, not of the handle
  ttl_ms:      u32                    // per kind: webcam 500, glass 8000, CellField a few frames
  format:      FormatId               // pixel format + size, or a tensor spec
}
```

- `generation` is the daemon's own counter, **not** the peer's `seq` (the USB path sends `seq` 0). It is the defense against slot reuse: a handle whose generation does not match the slot's current one is stale, whatever the contents look like.
- `sampled_ns` is copied into every result computed from the handle (provenance). A typed result then says what moment it describes, and a consumer can tell "fresh answer about an old frame" from "late answer about a fresh frame".
- Handles can be copied and stored freely. They confer no access.

## 5. The broker and the lease

One `Broker` per table. Its job is the slot table and nothing else:

```text
slot state:  Free ─▶ Published ─▶ (Leased × n) ─▶ Superseded ─▶ Retiring ─▶ Free
```

| State | Meaning | Who owns the bytes |
|---|---|---|
| Free | producer may write | producer |
| Published | newest valid content; mailbox points at it | broker |
| Leased(n) | n consumers hold leases (n ≥ 1) | broker, with n readers |
| Superseded | a newer frame was published; leases still outstanding | broker, draining |
| Retiring | no leases, GPU fences not yet known to be signaled | broker |
| Free | returned (kind `4` or `QBUF` sent) | producer |

Operations:
- `publish(slot, meta) -> Handle` (called when kind `2`/`Frame` arrives): bumps generation, marks Published, makes it the mailbox's newest. A previous Published slot with no leases goes straight to Retiring then Free: this is the existing "one-deep channel full, requeue at once" rule.
- `acquire(handle) -> Result<Lease, Stale|Expired|NotPublished|Revoked>`: succeeds only if generation matches, TTL has not run out, and the slot is Published or Superseded-and-still-valid for this consumer's policy.
- `Lease` is an RAII guard. It carries the handle and a **release condition**:
  - CPU consumer: released on `Drop`.
  - GPU consumer: released when the **fence of the submit that reads the slot** signals. The lease holds the fence; a fence is the only honest signal that the GPU finished with the bytes.
- `release` decrements; at zero, a Superseded slot moves to Retiring, and Retiring becomes Free (sending kind `4`) once its fences have signaled.
- `revoke_all(reason)`: bumps generation of every slot and marks leases Revoked. Used on yield, hide, device loss and format change. A revoked GPU lease is still waited on before the slot is returned, so revoke never makes a slot writable under a running dispatch.

### Policy knobs (per consumer)
- `max_leases` (start with 1): a consumer cannot pin the pool.
- `max_hold` in frames or ms (start with one present frame for GPU derive passes; 5 ms for CPU copy-outs): exceeding it is a bug, logged once per episode, and the lease is flagged for forced return at the next safe point (the fence).
- `accept_superseded`: whether a consumer may finish on a frame that was superseded while it held the lease (yes for derive passes, no for display).

### Invariants (testable)
1. A producer writes only Free slots (the existing peer rule).
2. **No consumer can make the producer wait.** At worst a frame is dropped and a counter rises.
3. `acquire` on an old generation always fails, including after wraparound of slot indices (the ABA case).
4. A Leased slot is never returned; a Retiring slot is returned only after its fences signaled.
5. The yield ack (kind `5`) is sent only after `revoke_all`, after every lease's fence has signaled, and after the imports are destroyed. This is the existing `Yielded` ordering made explicit.
6. Results inherit the handle's `sampled_ns`, `seq` and kind.

## 6. How a model reaches data

```text
 producers ──▶ Tier 1 pool ──(present loop lease)──▶ derive passes ──▶ Tier 2 products
                                                                              │ handles
                                                    per-task latest-wins slots │
                              scheduler (priority, budget) ◀───────────────────┘
                                   │ one request at a time
                              model runner: resolve handle ▶ tensor ▶ run ▶ typed result
                                   │ result = {value, source: sampled_ns/seq, ttl, tier}
                              typed channel / socket (sampledNs, ttlMs)
```

- **Per-task slot = latest-wins mailbox of handles.** A new handle for task T replaces the old one. The queue holds names, so replacement costs nothing.
- **Resolve late.** The runner calls `acquire` when it starts the task, not when the request was queued, so a request that waited past its TTL or lost its generation is dropped before any compute is spent.
- **Resolve into a private copy.** The runner copies or converts the product into the model's own input buffer (a double-buffered tensor, or the JPEG/PNG body of an HTTP request for the sidecar), then drops the lease. The model may take as long as it needs from there.
- **Results are typed and carry time.** Only results cross a socket. Handles, fds and tensors never do: this keeps the plan rule that the agent contract (MCP tools, three sockets, `queryScreenText` keys) is unchanged.
- **One model, many tasks:** each task kind has its own slot, its own typed result, its own TTL and its own output schema; the model's cached prompt prefix for each task stays warm. This is a scheduler concern, independent of the lease design.

## 7. Relationship to the Jetson and ACE plans

| Plan element | Relationship |
|---|---|
| G2 kinds `1` to `5` | Unchanged. The broker sits behind them. Kind `4` is sent when the broker retires a slot, not when a single consumer finishes. |
| G2 pool saturation drop | Same rule as invariant 2, now with a counter per source. |
| J2 sync before publish | Becomes "a handle exists only after publish": a precondition, not something consumers check. |
| J3 500 ms stall | A handle TTL (webcam kind: 500 ms). The overlay's check is `acquire` returning Expired. |
| G3 TensorRT shim (reads the CPU frame) | Would read a Tier 2 product in the future instead of its own SHM frame. No change needed now. |
| G4 VPI rescale | A derive pass: Tier 1 in, Tier 2 out, under the present loop's lease. VIC contention is the cost to measure. |
| G6 peer (if the shim moves out) | Cross-process lessee. Same protocol as G2 mirrored: the daemon owns the pool and shares fds with `SCM_RIGHTS`, the peer's release is a kind `4`-style message, and kind `3`/`5` handles its exit. The broker treats the peer as one consumer with `max_leases` 1. |
| ACE `sampledNs`/`ttlMs` | Same fields, so a handle's TTL and an ACE snapshot's TTL are one idea with per-kind values. |
| `MAX_AGE` 8 s on `TextMemory` | A Tier 2 handle TTL. Under the heat plan the word book's per-word `verified_ns` replaces "age since read". |

**Tension to settle early:** the present loop is the only Tier 1 lessee, so every derived product runs at the present/capture cadence (10 Hz today). That suits the heat field and crops. It does not suit anything that needs a faster or different clock; those need a different tier-1 lessee, which this design allows but charges for in pool slots.

## 8. Failure modes

| Failure | Behavior |
|---|---|
| Consumer panics or its thread dies holding a lease | RAII drops it. For a dead GPU consumer, `max_hold` expiry plus the fence force the return. |
| Fence never signals (device lost) | Broker marks the table Revoked, stops publishing, logs once; presents fall back as they do for a failed import. |
| Pool saturated | Producer drops; counter `dropped_no_free`; log latch once per episode (as the plan specifies). |
| Format changes mid-run (new `Started`) | New epoch: `revoke_all`, generation floor raised, handles from the old epoch are Stale. |
| Hide, lock, sleep | `revoke_all`, tombstone to typed channels, Tier 2 products cleared (matches "the book is cleared when hidden"). |
| Consumer slower than producer | Latest-wins: it sees newer handles and skips old ones. It cannot slow capture. |
| Peer restarts | Kind `3`/`5` path, then a new epoch on the next kind `1`. |

## 9. Measurements to take before trusting it
- Lease hold time p50/p99 per consumer, and the number of forced returns.
- Frames dropped for "no free buffer" per source per minute.
- Stale or expired `acquire` rejections per consumer (high counts mean a consumer is too slow or a TTL too tight).
- Age at result: result publish time minus `sampled_ns`, per task.
- Present-loop frame time p50/p99 with and without each derive pass (the plans already ask for this with TensorRT and VPI).

## 10. Where this goes (the gradient)

| Stage | What changes | Evidence that it is worth it |
|---|---|---|
| L0 | Today: an implicit single lease in the present loop | none needed |
| L1 | Name it: `Broker` with generations over the existing webcam and capture slots. **No behavior change.** | Tests for invariants 1 to 5 pass; frame time unchanged |
| L2 | Tier 2 products with stamps: `CellField` (heat plan P1/P2), crop ring | Heat plan acceptance (regional OCR matches full-page output) |
| L3 | Per-task latest-wins slots and a scheduler in front of the sidecar and an encoder | Measured age-at-result and no starvation of present |
| L4 | Cross-process lessees (G6 peer, ACE) on the same broker | A board table with lease hold times and drops |
| L5 | Replace a bespoke stage with a more general model behind the same handle-in, typed-out interface | A benchmark on your own captures that shows the general model is good enough at the power budget |

Each stage leaves the previous one working, and each has an exit if its evidence is missing.

### On small models versus general ones
This is a judgment, not a measurement. Always-on, high-rate, narrow work (text change, picture regions, OCR detection) is where a small specialized model or a shader fits an edge power budget; rare, open-ended, low-rate queries are where a general model earns its cost. The bitter-lesson argument says general models plus compute eventually win on capability. The design answer is to make the *interface* the stable thing: handles in, typed results with time and TTL out. Then replacing a bespoke stage with a general one is an L5 swap behind the same boundary, decided by a benchmark, and not a rewrite.

## 11. Open questions
- **Vulkan queues and threads:** consumers outside the present thread need either a second queue or a hand-off back to the present loop. I have not checked how `VulkanContext` exposes queues; this decides whether derive passes must stay in the present command buffer.
- **Sidecar transport:** the sidecar is HTTP through `llama-server` and crops are capped at about 1024 on the long side **[plan, perception_peer]**, so its input is a CPU-encoded crop, a Tier 2 product with an extra encode cost.
- **Platform buffers:** `AHardwareBuffer` (Android) and `IOSurface` (Apple) have their own lifetime and fence rules. The handle and broker abstract them in principle, but the pool-return step differs and is untested.
- **Task scheduler details** (preemption, cancel of an in-flight decode, prefix cache reuse across tasks) depend on the runtime chosen for the sidecar. I have not verified what `llama-server` exposes for this.
- **Does anything other than the present loop need Tier 1 at all?** If the answer stays no, L4 and the pool-slot cost in section 7 never appear.

## 12. Suggested first ticket (L1)
`Broker` over the existing webcam slots only: generation counter, `acquire`/`release` for the present loop, `revoke_all` on yield, a counter for drops, and pool tests in the style of GJ2.6 (no hardware): ABA, RAII release, revoke-then-ack ordering, no-block under saturation. Acceptance: all existing webcam tests unchanged, present frame time unchanged within noise, and one new log line per episode of saturation. It is mostly naming what `note_webcam_frame` and `flush_webcam_retire` already do.
