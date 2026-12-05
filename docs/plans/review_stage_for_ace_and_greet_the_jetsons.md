# Design review: `stage_for_ace.md` (AO0–AO6) and `greet_the_jetsons.md` (G0–G6)

Reviewed 29 Nov 2026. Sources read in full: both plans, plus the linked `ace_omni.md` and `architecture.md`. `meet_the_jetsons.md` was not read. **I reviewed the plans, not the Rust or C++ source.** Where I say "the plan says", that is the plan's own claim about the code. Claims about NVIDIA hardware or driver behavior come from my background knowledge, not from a test on a board. They are marked **[verify]**.

## Verdicts

| Plan | Verdict |
| --- | --- |
| **stage_for_ace** | **Approve the shape, with 4 must-fix items.** The daemon-side design is idiomatic and non-blocking. The weak spots are the wire framing, time semantics, the Kit-side consumer, and the 10 Hz mouth. |
| **greet_the_jetsons**, G0, G1 | **Approve.** Pure selectors, a reader trait, fallbacks that stay quiet, no `cfg` in `overlay.rs`. |
| G2 (Argus peer) | **Changes required.** The buffer ownership protocol is missing, and frames carry no timestamp. |
| G3 (TensorRT) | **Changes required.** It cannot be done as a pure `dlopen` from Rust, and it has no GPU-contention or hang guard. |
| G4 (VPI) | **Approve** with minor notes. |
| G5 | **Reorder.** It should become a precondition for G2, not a later ticket. |

## The paradigm to check against

The kernel's idiom is already clear from `TextMemory::publish` and `queryScreenText`:

1. The producer posts a complete message and never waits for a consumer.
2. The consumer reads the latest complete message.
3. The message carries its own age (`seq`, `engineFrame`, `ageMs`, `workedMs`). It expires after `MAX_AGE` (8 s).
4. A mismatch is refused whole (columns of unequal length are rejected).
5. Slow producers degrade the data's freshness, never the present loop.

Every handoff in both plans should be a latest-wins mailbox with four properties:
- the producer's **capture time** on a monotonic clock
- a **source sequence** number
- a **TTL** at the consumer
- an explicit **"gone" signal**, distinct from "silent"

Most of the findings below are places where one of those four is missing.

---

# Part 1 — Stage for ACE

## What is right

- **Unidirectional.** The peer only reads. Bytes the peer writes are discarded (AO1.1). Omniverse can't feed back into the daemon's timing. This matches "second view of the same seat."
- **The overlay hands over a snapshot and does nothing else (AO1.3).** It does not encode JSON and it does not call `send`. A `stage` thread owns the slot and the 100 ms clock. This is the same shape as `screen-text` posting to `TextMemory`.
- **One coherent snapshot.** Heat, marks, seat, aim and mouth are all read on the overlay thread in the same frame. That avoids a torn view of the avatar's state.
- **No new surface for the agent.** There is no new MCP tool, `Proposal` variant or `queryScreenText` key, and nothing dense goes on `presence.sock`. Rules 1–3 and 7 are sound.
- **A missing peer is a non-event.** There is one log line, the desktop runs unchanged, and `stage_choice` defaults to quiet.
- **Local-compass commands are kept out of the ACE rig (AO3.4, AO6).** Mapping `gestureTheta` onto a different skeleton is deferred. That is correct, because the 181-joint MakeHuman rig and the ACE biped don't share joint names.
- **`AnimationDataService` and protobuf stay out of the daemon.**

## Must fix

### S1. A stream socket with "short write drops the line" can corrupt framing (AO1 §2)

On a `SOCK_STREAM` socket, a non-blocking write that sends 4 KB of a 10 KB line has already put bytes on the wire. You can't drop it afterwards. The peer then receives half of line N glued to the front of line N+1. That is a decode error, and it loses both lines.

Options, in order of preference:
- **`SOCK_SEQPACKET` (or `SOCK_DGRAM`) on a Unix socket.** The kernel delivers or drops a whole message. This matches the "drop the line" semantics in the plan and gives free framing. It is also what the Argus socket in G2 already needs, since G2 sends "one datagram". Use one idiom for both.
- **Keep `SOCK_STREAM`, with a one-slot pending buffer.** If a line is partly written, finish it before taking the next snapshot. If it can't finish within the next tick, close the connection and let the peer reconnect.
- **Add a length prefix** so the peer can resync after a partial write.

Also write with `MSG_DONTWAIT | MSG_NOSIGNAL`. A dead peer otherwise raises SIGPIPE in a process that owns the Vulkan device. Add an acceptance test with a deliberately slow reader that has a full send buffer. The current AO1.2 only covers the happy loopback case.

### S2. Time is the encode time, not the observation time, and "silent" is ambiguous (AO0 §3, AO1 §3)

- `timeMs` is "the encode time, unix milliseconds". The consumer needs the time the heat grid was sampled. That is the present fence for `collect`, one to two frames older than the encode, plus up to 100 ms of slot wait. Use a monotonic clock (`CLOCK_MONOTONIC`, same host) for the sample time. Keep wall-clock only for logs. This is the same discipline as `engineFrame` / `engineFrameNow` / `ageMs` in `queryScreenText`. Reuse those names.
- `seq` increments per write. If the thread has no new snapshot, it is unspecified whether it resends the old one. If it does, the peer can't tell a re-sent stale snapshot from a fresh one. Define two numbers: `seq` (per write) and `frame` (source frame). Define "no new snapshot" as "send nothing".
- While `hide` is true the slot is `None` and **nothing is sent**. The peer can't tell "hidden" from "daemon hung or dead". The marks and heat then stay on the Omniverse plane forever. The `ace_omni.md` sketch had `remaining_seconds` on marks and the ticket dropped it.

  Fix this in three parts:
  1. Send one explicit tombstone line (`"hidden": true`) on the visible→hidden edge.
  2. Give the peer a **TTL equal to the kernel's `MAX_AGE`**, and fade or clear after it.
  3. Clear on disconnect.

  AO2 and AO3 currently say "keep the previous texture" on a decode error. They are silent on staleness.
- `jawOpen`, `talking` and `seat` should use the same sample time rules.

### S3. The Kit peer is specified as a socket reader, not as a non-blocking consumer (AO2 §5)

The daemon side is carefully non-blocking. The consumer side is where the first stall will happen, because Kit's update loop runs the renderer. The script must not do a blocking `recv` on that thread. USD stage edits also need to happen on the main thread. **[verify]** against the Kit/`omni.kit.app` version you pin.

Specify the peer's shape:
1. A reader thread or asyncio task drains the socket and keeps **only the newest** parsed snapshot. If three lines arrived in a frame, apply one.
2. The per-frame update callback applies that mailbox once, inside one USD change block.
3. Write the heat into a persistent dynamic texture in place. AO2 §3 says "replaces the texture when `cols` or `rows` change", which is fine. Never recreate it per line.
4. Retry-on-refuse every 1 s runs on the reader thread, never on the update callback.

Add acceptance AO2.5: a reader fed 100 lines in one tick applies only the last, and the apply function does no socket I/O. All of that can be tested in system Python with no `pxr`, like AO2.1 and AO2.3.

### S4. A 10 Hz mouth will be visibly wrong, and the audio is local (AO1 §3, AO3 §3)

- `jawOpen` is sampled once per 100 ms with a 100 ms gate, then applied in Omniverse. Mouth motion for speech is on the order of 10–20 Hz. A 10 Hz sample cannot represent it without aliasing, and the jaw will look like it is stuttering.
- Piper plays audio in the daemon's speech environment. The stage lags that audio by at least the snapshot delay, which can be 100–200 ms (the `ace_omni.md` success criterion). Lip-sync that trails audio by 150 ms is noticeable.

Recommended:
- Split the traffic into a **slow lane** and a **fast lane**:
  - Slow lane: heat and marks, at ≤10 Hz as planned.
  - Fast lane: `{talking, jawOpen, seat, aim center}`, a ~60-byte message at 30–60 Hz, from the same thread, with the same latest-wins slot. The overlay present rate may cap it. Check what `tick_avatar` runs at.
- Better still for the mouth: send **timestamped jaw samples with an audio-playhead time** (monotonic time at which that sample is audible). The peer delays its own render by a fixed few frames and interpolates. That is the time-rectified version of "most recent output": the peer interpolates against its own clock instead of snapping to the last value.
- Whatever the rate, the peer should smooth `LookAtTarget` and `Seat` (a critically damped follow) and not jump at 10 Hz. ACE look-at graphs generally want a continuous target. **[verify]**

## Should fix

- **S5. The overlay lock must be a swap, not a held lock.** `Mutex<Option<StageSnapshot>>` is fine. Specify that the overlay does `*slot.lock() = Some(snap)` (or `replace`), and the stage thread does `slot.lock().take()` and encodes **after** releasing. Otherwise the overlay can wait on a lock held across `stage_line`. An `Arc<StageSnapshot>` or a triple-buffer gives the same result without cloning the 1,296-value vector under the lock. Also build the snapshot only when the 100 ms gate is due (an atomic "last sent" the overlay checks). Otherwise a 10 Hz present builds and discards a snapshot every frame for nothing.
- **S6. Payload growth.** At 48×27 the line is about 10 KB. `MAX_COLS×MAX_ROWS` is 192×108, which is 20,736 floats and about 200 KB per line, 2 MB/s of text JSON through the line-oriented socket. Round values to 3 decimals, or quantize to `u8` base64, and state the cap in AO0.
- **S7. The `Ace` backend refusal in AO4 is safe,** because it loads at process start and spawn never loads a mesh. The new `LocalGaussian` check ("needs `Breathe` and `Point` clips") only applies to opt-in manifests, so existing assets are unaffected. No concern.
- **S8. AO5 attributes are not Animation Graph variables.** Writing `presence:talking` and `presence:jawOpen` onto `/World/Presence` doesn't by itself drive an Omniverse Animation Graph. A graph reads its own variables, which are set through the anim-graph Python API or a bridge. **[verify]** The README contract in AO5 §2 should say who sets those variables. Otherwise the operator's graph "binds to" attributes nothing updates. Put this question into the Kit table as its own row so it is answered when someone first runs it.
- **S9. Disclose the 10 Hz heat cadence on the peer.** Heat comes from the present fence, so it is already one to two frames behind the marks it was stamped with. That is fine. Put it in the README so nobody debugs it as a bug.

## Suggested contract (add to AO0)

```json
{ "magic":"PSTG", "version":1,
  "seq": 812,            // per write
  "frame": 4410,         // source present frame, same idea as engineFrame
  "sampledNs": 0,        // CLOCK_MONOTONIC when the heat grid was collected
  "ttlMs": 8000,         // the kernel's MAX_AGE; peer fades after this
  "hidden": false,
  ... }
```

Send the fast-lane fields (S4) under their own `magic` (for example `PSTM`). Peers that don't know it skip the message.

---

# Part 2 — Greet the Jetsons

## What is right

- **G0 selectors take a string, not the environment,** so they are testable. The desktop default is silent. An unknown value logs once and falls back. This is the right idiom.
- **A `ScreenReader` trait that returns `WordColumns`, with `publish` unchanged.** Every provider goes through the one gate that refuses unequal columns. Words are in capture pixels. `blank_disc` and the window mask still apply. This is the best-factored part of the plan.
- **The sampler stays one thread with the `spawn(memory, enabled)` signature,** and inference runs only after a capture and only while enabled. A slow reader can only make the data older, never block the present. `MIN_GAP` and `MAX_AGE` are left alone.
- **Peers are processes** (Argus), so the daemon doesn't link `libargus` and CI stays free of JetPack. Rule 2 and the "no `cfg` through `overlay.rs`" rule are good.
- **`WebcamMsg` is extended with a format,** instead of a new code path. The same `import_dmabuf` is used, and `stride_ok` is a pure function with a test.
- **G1 is mechanical** (`daemonDir(arch)`, `stagePaths`) and the npm `cpu` filter is left alone until a board has run the ritual.

## G2 — Argus peer: changes required

### J1. No buffer ownership protocol (G2 §3)

The wire has `started` (3 fds), `frame(index)` ("a buffer index the peer has finished writing") and `yielded`. There is **no release message from the daemon**. With a pool of three:
- The peer writes into a buffer while the daemon's GPU is still sampling it for the body's color. That is tearing, or a read of half-converted RGBA.
- Alternatively the peer must wait for a free buffer, and then it blocks.

Both break the principle. Specify a **triple-buffer mailbox** (one being written, one latest-complete, one being sampled):
- The peer owns "writing". It publishes `frame(index)` and then moves to the next free buffer.
- The daemon claims the newest published index and sends `release(index)` once the present fence says it is done. Alternatively it does so implicitly by sending its "now sampling" index, which is cheaper.
- If the peer finds no free buffer, it **drops the frame, or overwrites the oldest unclaimed one**. It never waits.
- Add the matching acceptance test: kinds `release` and "peer has no free buffer" both resolve without blocking.

### J2. Cache and GPU sync **[verify]**

On Tegra the buffer is NvMap memory. After the VIC `NvBufSurfTransform` writes it, the peer should call the matching `NvBufSurfaceSyncForDevice`, and there needs to be a defined point where the Vulkan side is allowed to read. A dma-buf fence or `sync_file` sent with `frame(index)` is the clean way. If the driver doesn't give implicit sync for these buffers, the peer should wait on the transform before it publishes the index. Say which, and record it in the board table.

### J3. No timestamp on frames (G2 §3)

`frame` carries only an index. The body's color then has no age, so the daemon can't tell a live webcam from one that stopped an hour ago. Add `ts_ns` (the Argus sensor timestamp, converted to the monotonic clock) and `frame` count to kinds 1 and 2. Add a **webcam TTL** (a few hundred ms). When the peer has been silent longer than that, the avatar returns to sampling the desktop rather than freezing on the last frame. "Peer absent" in GJ2.4 only covers a peer that was never there.

### J4. Precondition risk: zero-copy dma-buf import on Tegra's Vulkan **[verify]**

The whole of G2, and the desktop-capture path in the overlay, hinge on `VK_EXT_external_memory_dma_buf` importing a dma-buf from a Tegra-side producer (NvMap). The plan records `zero-copy dma_buf import: yes|no` in the ritual but doesn't say what happens on "no". Add a probe as the first step of G2, before the peer is written:
- Run the daemon's `supports_zero_copy_capture` on the board and record the answer.
- If it is `no`, the options are a CPU-visible mapped copy at a reduced rate, or a CUDA/EGL interop. Write that as a decision in the plan before any peer code.

## G3 — TensorRT: changes required

### J5. TensorRT is not a C ABI (G3 §3–§4)

`libnvinfer` exposes a C++ API (`IRuntime`, `ICudaEngine`, `IExecutionContext`). Only the factory functions are C-linkage, and they return C++ objects. Rust can't call methods through vtables safely by `dlopen`. In practice G3 needs a small C++ shim with a C ABI (`trt_load(engine) / trt_infer(...)`), built on the board. It also needs `libcudart` for device buffers and streams, not just `libnvinfer.so`.

Two clean options:
- **A `libpresence_trt.so` shim, `dlopen`ed.** It compiles on the board, exposes a C ABI, and is never linked at build time. This is consistent with rule 2.
- **A peer process** like the Argus peer, writing `WordColumns` to a socket. This is what G6 already describes for DeepStream, and I'd prefer it for the next reason.

### J6. GPU contention and fault isolation

- On Jetson the Vulkan present, `avatar_expand.comp`, `screen_heat.comp` and TensorRT all share **one GPU**, and a long inference kernel can delay a Vulkan submit. The plan says the sampler doesn't sleep between passes while active (Tesseract is CPU, so that was safe). With a 30 ms TRT pass the GPU becomes continuously busy, and the 10 Hz present sees hitching. **[verify]**
- Add an acceptance criterion that doesn't exist yet: **present-loop frame-time p99 with `trt` on, versus off.** Also add a duty-cycle limit, such as a `MIN_GAP` that stretches if the present's frame time overshoots. Use a low-priority CUDA stream. Consider DLA offload where the engine allows it.
- An in-process CUDA error, or a hang in a synchronize call, takes down the daemon that owns the layer-shell and the Vulkan device. A hung `read` on the single sampler thread also means the book silently expires and `fresh` goes false with no fallback.
  - If TRT stays in-process, add a **per-read deadline**. When it is exceeded, mark the reader dead and swap in `TesseractReader`. G3 §3 only falls back on load failure.
  - A peer process gets this isolation for free.

### J7. Smaller G3 points

- **Warm-up.** Deserializing an engine and creating a context can take seconds, and G3 §6 does it on the first `read`. It is off the present thread, so it's safe, but do it when the thread starts with `enabled` true, so the first reading isn't late.
- **Frame time stamp.** Make sure `Reading.at` (and so `ageMs`) is the capture time, not the post time. Tesseract's 2.7 s `workedMs` already makes this visible. TRT makes the difference smaller, but the rule should still be written down.
- **Upload cost.** The frame arrives as an 8 MB RGBA SHM copy and is uploaded to the device each pass. Reasonable for v1 and consistent with the "second capture" decision. Note a later zero-copy path (the overlay's dmabuf into CUDA) as a G6-era optimization, and don't do it now.

## G4 — VPI: approve

- Putting the rescale on VIC rather than the GPU is the right idea for the contention point above, because VIC is a separate engine. The CUDA fallback reintroduces GPU load, so log it prominently.
- `vpiImageCreateWrapperHostMem` on the SHM frame, plus the sync, may cost more than it saves at 1080p. The board record in GJ4.4 should include the measured time with and without. Also note that VIC is shared with the Argus peer's `NvBufSurfTransform` in G2.
- `place_on_capture` should round with `floor` for `x, y` and `ceil` for `x + w, y + h`, so a mapped box always contains the word. The locate path checks the crop before a tint, and `round` can shave a pixel off the edge.
- Downscaling hurts Tesseract on small text. Because the variable is off by default and applies to "every reader", add a one-line warning in the README that it is meant for TRT.

## G5 — Reorder

G1's ritual assumes a wlroots compositor (Hyprland, or Weston built with layer-shell and screencopy). The L4T desktop images ship GNOME by default, so getting wlroots working on a Tegra display stack is real work, and **it could block everything**. **[verify]** G5 comes last, "after the board table". Move the compositor and protocol probe, which is just the board table's first seven rows, **before G2**. A 20-minute probe tells you whether G2–G4 are worth writing before you write them.

## What non-blocking looks like in both plans

| Handoff | Plan | Latest-wins | Producer never waits | Age carried | Verdict |
| --- | --- | --- | --- | --- | --- |
| overlay → `stage` thread slot | AO1 | yes | yes | no (S2) | fix S5 |
| `stage` thread → peer socket | AO1 | yes | yes, but partial writes corrupt framing (S1) | no (S2) | fix |
| peer → Kit USD apply | AO2 | not specified | not specified (S3) | no | fix |
| local jaw → ACE stage | AO3 | sampled at 10 Hz | yes | no (S4) | fix |
| sampler → `TextMemory` | G0/G3/G4 | yes | yes | yes | approve |
| Argus peer → daemon webcam slot | G2 | yes (index) | peer may block with no release (J1) | no (J3) | fix |
| TRT inside sampler | G3 | yes | present can stall via the GPU (J6) | partial | fix |
| VPI rescale | G4 | n/a | VIC, off the present path | n/a | approve |

## Suggested order of changes

1. AO0/AO1: switch the stage socket to `SOCK_SEQPACKET`, add `frame`, `sampledNs`, `ttlMs`, the `hidden` tombstone, and the swap-and-release slot. Add the slow-reader test.
2. AO2: add the "newest wins, apply on the update tick" rule and AO2.5.
3. AO1/AO3: add the fast lane for `jawOpen`, `seat` and the aim center, with timestamps. Add peer-side smoothing.
4. G5 probe moves ahead of G2. Add the zero-copy probe (J4).
5. G2: add `release(index)`, `ts_ns`, the webcam TTL and the sync rule.
6. G3: choose the shim or the peer. Add the present-p99 acceptance and a read deadline with fallback.

If these changes are made, I'd approve both plans without further comment. I'd be happy to turn any of these into edits to the plan files.

---

# Addendum: re-review of the revised plans (4 Dec 2026)

Scope: I re-read the revised `stage_for_ace.md` and `greet_the_jetsons.md` against the review above. This is a read of the plan text, not the code, and I did not re-read every acceptance line. Hardware behavior is still marked **[verify]**.

## Outcome

**Approved.** Every must-fix item is adopted or decided with reasons I accept. The items below are small additions, not blockers.

## Where the revisions overrule my review

- **S4, no 30–60 Hz mouth lane (agreed).** I proposed a fast lane of jaw samples. The revision sends the cue curve once per clip (`PSTF`), stamped with `CLOCK_MONOTONIC` at `Playing.start` and the audio latency, and the peer samples it on its own clock. That is the better design. Delivery delay drops out of the mouth, and the 60 ms fade is reproduced instead of approximated. A sampled lane would have re-encoded a curve the daemon already holds.
- **J5, shim before peer process (agreed).** A board-built `libpresence_trt.so` with a C ABI keeps the frame inside the daemon. The peer is the G6 escalation, not the first shape.
- **J7, `Reading.at` stays the publish instant (agreed).** Moving it to capture time would age a Tesseract reading by its whole `worked` time, so `ageMs` and `MAX_AGE` would no longer mean what they mean today.
- **J2, a publish rule instead of a `sync_file` (accepted).** Wait for the transform, sync, then send kind `2`. Tearing is recorded on the board and gets a ticket only if seen.

## Adopted as I asked

Stage: `SOCK_SEQPACKET` with `MSG_DONTWAIT | MSG_NOSIGNAL`, the slow-reader test (AO1.4), `sampledNs` / `frame` / `ttlMs` / `hidden`, the hide tombstone, swap-and-release slot, newest-wins mailbox on the Kit peer, TTL and hidden clearing (AO2.6), rounded values, and `set_variable` scoped to operator-named variables.

Jetsons: release and yield-ack kinds (4 and 5), drop-when-no-free-buffer, `seq` and `ts_ns` on frames, a 500 ms silence timeout, floor/ceil in `place_on_capture`, the shim's C ABI with a low-priority stream and a 500 ms deadline, `trt_open` at thread start, and the G5 compositor probe moved before G2.

## Remaining items

### Stage for ACE

- **R1. State the clock domain.** `PSTF` playhead math compares `playheadOriginNs` with the peer's `time.monotonic_ns()`. That is correct only because both processes are on one host and share `CLOCK_MONOTONIC`. Write that assumption into AO0 as a rule. A peer in a container with its own time namespace, or on another machine, would show the mouth drifting with no error. **[verify]** that Python's `time.monotonic_ns()` maps to `CLOCK_MONOTONIC` on the pinned Kit's Python.
- **R2. Bound the mouth when `ended` is lost.** The daemon retries a dropped `PSTF` end (AO1 §7), but the peer should not depend on it. Add a peer rule: once `t` is past the last cue plus the fade, `sample_jaw` returns 0 and `presence:talking` goes false without an end datagram. The same applies when the daemon disappears mid-clip. A disconnect should zero the jaw and clear `talking`.

### Greet the Jetsons

- **R3. A trigger for the GPU-hitch decision (J6).** The plan defers any duty-cycle fix until "the board table says the layer hitched". The Board table has no row that would say so. Add rows for present-loop frame-time p50 and p99 with `PRESENCE_SCREEN_TEXT=trt` on and off, over the same 60 s window, and a note of the present rate. Without them the deferred ticket has no trigger.
- **R4. Make the G6 promotion automatic.** The plan says a CUDA fault that kills the daemon promotes the shim into a peer. The 500 ms deadline catches a hang but not a fatal fault. Add one line to G3: the first daemon death traced to the shim (a crash with a CUDA or `libpresence_trt` frame in the backtrace) is the trigger. Record it in the board table, and don't revisit it.
- **R5. Probe the NvMap import first (J4).** G2 stops if the first kind `1` import fails, which is safe. It would still save time to run a throwaway import of one `NvBufSurface` fd before the peer's socket code is written. It can be a few lines in the board ritual and one Board table row ("NvMap RGBA fd imports: yes/no").
- **R6. VIC contention.** G2's `NvBufSurfTransform` and G4's rescale share VIC **[verify]**. GJ4.4 records rescale time. Add the Argus kind `2` rate with the long-edge variable on and off, so a G2 frame-rate drop is visible.

## Suggested next steps

1. Add R1 and R2 to AO0/AO3.
2. Add R3 and R5 as rows in the Board table, and R4 as one line in G3.
3. Run the board ritual. The plans have no more design questions that the board can't answer.
