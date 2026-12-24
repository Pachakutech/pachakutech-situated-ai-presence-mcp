# Heat grid as the shared dependency for screen-reading actors

*Draft plan, written against `daemon/` on `master` (screen_heat.rs, shaders/screen_heat.comp, screen_text.rs, overlay.rs, placement.rs). Facts read from the code are marked **[code]**. Everything else is proposal. This plan stops before any Vulkan inference work; that is a later plan (section 9).*

**Implementation of the first four steps** is `heat_shared_impl.md`. The crossing signature is already in `cells[id].cb` as `sig + 10`. Those tickets measure that channel and, once the numbers say a quiet page stays quiet, skip a clean frame. They do not add a second buffer, and they do not add columns to `queryScreenText`. **P4 and P5** are `heat_pictures_impl.md`. That note answers the atlas check in section 5: the appearance atlas is not a crop source. Section 9 stays here.

The measured runs are in section 7a. The blocks are [`heat_session_record.md`](heat_session_record.md). The verdict is [`complete/heat-epic-done.md`](complete/heat-epic-done.md).

## 1. Goal

Make the heat shader the one place that decides **which parts of the screen changed and what kind of content they hold**. Every screen-reading actor then asks that question of the heat grid instead of re-reading the whole frame:

1. OCR (Tesseract today, any engine later) re-reads only regions whose text changed.
2. A picture-region proposer for the image encoder takes regions that are picture-like and stable.
3. Future actors subscribe the same way.
4. If the heat layer fails, each actor falls back to today's whole-frame behavior.

## 2. What the code does today

- **[code]** `screen_heat.comp` runs on the imported capture image once per capture tick (10 Hz) in the overlay's command buffer. It writes one `Cell {heat, luma, cb, cr}` per 40 px cell (up to 192 x 108).
- **[code]** `heat` is a weighted blend of terms: text (1.0), selection (0), edges (0.04), color (0.18), motion (1.2), "letters changing in a cell that already looks like text" (8.0). The blend is tuned for **seating the disc**, not for change detection.
- **[code]** `collect()` copies back only `heat` (the first float of each cell). Luma, cb and cr stay in the buffer and are never read by the CPU. `stamp_visible_marks` then overwrites cells under highlights. Cells under the disc are written as 0.
- **[code]** `HeatGrid` carries no frame number or timestamp.
- **[code]** `screen_text.rs` runs on its own thread with its own `WlrScreenSource` (a second shm screencopy), blanks the disc to grey, writes `frame.ppm`, spawns `tesseract --psm 3 tsv` on the **whole frame**, and posts one frame-coherent `Reading` (columns text, x, y, w, h, conf). `MAX_AGE` is 8 s; the loop gap is at least 100 ms.
- **[code]** `GlassStamp.frame` is the engine capture counter, and OCR records it as `engine_frame` before it captures.

### Consequences
1. The OCR double-work is real: a second copy and a full-page pass of a screen that mostly did not change.
2. **The blended `heat` cannot be reused as a dirty signal.** Motion and "changing" are mixed with static text-ness, the disc and marks are masked to 0 or overwritten, and nothing says which frame it belongs to.
3. The two threads run on different clocks, so "cell changed in heat frame N" does not describe OCR's capture directly. Section 5 handles this.

## 3. Design

P0–P3 do not build this buffer. P4 writes `text`, `color`, and `edge`, as `heat_pictures_impl.md` binds.

### 3.1 New per-cell signals (shader side)
Add a second SSBO, `CellSignals`, one `uvec4`/`vec4` per cell, written by the same dispatch. The existing `Cell` buffer and the `heat` blend stay byte-identical, so placement does not change.

| Signal | Meaning | Notes |
|---|---|---|
| `text` | fine-horizontal-luma text-ness, **unweighted** | already computed |
| `changed_text` | the "changing" term on a text-like cell, **unweighted** | already computed; this is the OCR trigger |
| `motion` | luma/chroma change since previous capture, unweighted | already computed; separates animation from text edits |
| `chroma` | chroma spread | already computed; picture-likeness |
| `sig` | 16-bit quantized content signature of the cell (gradient and luma histogram bins) | **new**; detects change against a **stored older** signature, so it works across non-adjacent frames |

Rules for the shader:
- Cells inside the disc are masked (as today). Highlight rects are **not** masked for signals: the signals describe the desktop, while `heat` keeps its mark handling.
- The previous-capture comparison already exists (`have_prev`). The `sig` comparison happens on the CPU against a per-cell stored value, so each consumer can hold its own baseline.

### 3.2 CPU side: one `CellField`, published with a stamp
`collect()` additionally reads `CellSignals` and builds a `CellField`:

```
CellField { engine_frame, sampled_ns, cols, rows, cell_px,
            text[], changed_text[], motion[], chroma[], sig[] }
```
- Published as the latest value in a shared slot (`Arc<Mutex<Option<Arc<CellField>>>>`, newest wins), like `TextMemory`. No consumer blocks the overlay thread.
- The CPU also maintains a **change ledger** per cell: `last_change_frame[c]` (the last engine frame where `changed_text` or `sig` moved past threshold). This one array is what makes consumers correct under different clocks (section 5).
- Readback cost: at most 192 x 108 x 16 B = about 330 KB per tick, about 3.3 MB/s at 10 Hz. Cheap, but measure it (item P0, reported in 7a).

### 3.3 Region extraction
`regions_since(frame_stamp, kind) -> Vec<Rect>` over the ledger:
- Dirty cells for **text** = cells with `last_change_frame > frame_stamp` and `text` above threshold now or earlier.
- Dilate by one cell (strokes cross cell borders; text lines are wider than 40 px).
- Merge into rectangles (connected components, then horizontal-line merging), clamp to the screen, and exclude the disc square.
- If dirty area exceeds a fraction (start at 40% of cells), or too many rects (start at 6), return `Full` and the consumer does a whole-frame pass. Scrolling and window switches land here.

### 3.4 Fallback contract
- `DirtyMap` is an enum: `Regions(Vec<Rect>)`, `Full`, `Unknown`.
- When heat is unavailable (`note_failure`, capture disabled, session just un-hid, shader not running) every consumer receives `Full` or `Unknown` and behaves exactly as today. A new consumer must pass its own "heat gone" test.
- Heat is a **soft dependency**: it saves work, never gates correctness.

## 4. Consumer A: regional OCR (behind a backend trait)

### 4.1 Backend trait
```
trait TextBackend { fn read(&mut self, img: &Image, rect: Option<Rect>) -> Result<Words, String>; fn name(&self) -> &'static str; }
```
`Tesseract` is the first implementation (today's `ocr_frame` logic, psm 3 for `Full`, psm 6 for a crop; the architecture doc already says crops stay on 6). Later engines implement the same trait. Normalize confidence to 0..1 at the trait boundary and add an `engine` field to `Reading`.

### 4.2 Word book instead of one-shot message
Regional reads break "every word from one capture". Replace the single `Reading` with a **book** whose words carry their own stamp:
- Per word: `text, x, y, w, h, conf, read_frame, verified_ns`.
- A region read **replaces** every word whose center falls in the region, and keeps the rest.
- `verified_ns` is bumped by two events: the word was read, or heat later saw its cells **unchanged** (`last_change_frame` still <= `read_frame`).
- `MAX_AGE` (8 s) applies to `verified_ns`, not to the read time. A page that is still on screen stays offered; one that stopped being verified goes away.
- The wire format keeps its columns and equal lengths (`coherent()` stays). Two columns are added: `readFrame` and `ageMs` per word. This is **a protocol change for `queryScreenText`**; check the MCP schema and the locate and tour code that read it (they keep words in a window), and keep the old fields as they are.

### 4.3 Correctness rule across clocks
1. OCR records `F0 = glass.frame` **before** its capture (as today).
2. It reads regions from `regions_since(F_clean)`, where `F_clean` is the frame stamp of the previous completed read of those cells.
3. After the read, only cells whose `last_change_frame <= F0` are marked clean. Anything that changed after `F0` stays dirty for the next pass, because the OCR capture might have predated that change.
4. Dilation covers the case where the heat frame and the OCR capture differ by a frame or two.

### 4.4 Safety nets
- A full-page pass every 30 s (tunable) even if nothing looks dirty. This catches false negatives in the shader (grey type rewritten with a barely moved mean is why "changing" exists, but it is the weak point).
- A full pass on: un-hide, lock/unlock, workspace change, `openwindow`/`closewindow` (the Hyprland socket2 watcher in `overlay.rs` already sees these; share it, do not open a second connection), and any `Full` from 3.3.
- Tesseract is spawned per region today's way (process per call). Cap rects per pass (6) and merge to keep spawns bounded. A single stacked-crop image is a possible later optimization; so is linking libtesseract.

### 4.5 Acceptance (on recorded sessions)
Record a set of real sessions (reading, coding, browsing, scrolling, a video). Replay both paths on the same frames. The measurements are taken with the P0 instrumentation and written up in the before and after report (section 7a).
- Word recall and precision of the regional book against full-page output, at least 0.98 each on stable content; positions within 2 px.
- Latency from a text change to it appearing in the book: p95 not worse than the current full pass.
- Tesseract CPU-seconds per minute: report the ratio. Target at least 3x less on mostly-static sessions (a target, not a measured figure).
- Zero regressions in the `queryScreenText`, locate, and tour tests that exist today.

The runs that exist, and the targets still open, are in section 7a.

## 5. Consumer B: picture-region proposer (for the image encoder)

The proposer is the heat-side half. The encoder choice is **deferred**: any small open-vocabulary image encoder behind a trait returning a vector.

- **Region rule:** connected cells with low `text`, high `chroma` or high texture variance, size at least some minimum (start 160 x 120 px), and **stable** for N consecutive frames (start 5, about 0.5 s), so scrolling and video do not generate work.
- **Embed-on-change only:** key each region by position plus a hash of its `sig` cells; recompute only when the key changes. Cache the vector.
- **Crop source:** the `screen_patch.comp` atlas already copies screen rectangles into tiles on the GPU; check whether its tile size (`TILE`) and tile count fit picture crops before adding a second copy path. If not, a small dedicated crop pass is needed. Answered: the atlas does not fit. See `heat_pictures_impl.md`.
- **Output:** a typed channel `pictureRegions` with `{rect, embedding or label, sampledNs, ttlMs}`, matching your existing convention.
- **Crop ring:** a fixed-size ring of crop buffers (latest-wins, drop-oldest). A full ring drops the proposal. It never blocks the overlay.

## 6. Scheduling shared by all consumers
- One budget per second for consumer work and one priority order (placement > OCR > pictures). A consumer that misses its budget skips and says so in a log line.
- Every consumer logs one line per pass with: engine, regions, area fraction, ms, and whether it fell back to `Full`. These lines are the data for tuning thresholds.

## 7. Work breakdown

The P0–P3 rows are superseded by `heat_shared_impl.md`.

| Step | Deliverable | Done when |
|---|---|---|
| P0 | Instrumentation only: per-tick fraction of cells whose `changed_text`/`motion` is above threshold; OCR ms; readback cost; present frame time. Logs must be machine-readable so the report script can consume them | A recorded baseline (the **before** data, section 7a); decide whether the thresholds are sane |
| P1 | `CellSignals` SSBO, shader outputs, `offset_of!`/size asserts like `HeatPush` | A golden test shows `heat` output byte-identical to before; signals match a CPU reference on synthetic images |
| P2 | `CellField`, ledger, `regions_since`, `DirtyMap`, `Full` fallback | Unit tests: dilation, merging, disc exclusion, threshold-to-`Full`, stale-field handling |
| P3 | `TextBackend` trait; Tesseract behind it; word book; correctness rule 4.3; safety nets 4.4 | Acceptance 4.5 on recorded sessions, **and the before and after report (7a) generated and reviewed** |
| P4 | Picture-region proposer and crop ring, no encoder yet | Regions on recorded sessions match hand-marked pictures; stability gate keeps video out |
| P5 | Encoder behind a trait, cached embeddings, `pictureRegions` channel | Cache hit rate and ms recorded; report (7a) regenerated with the picture rows |

Each step leaves the daemon runnable. P1 changes no behavior; P3 is the first user-visible change and can ship behind an environment switch, with the whole-frame path as the default until the before and after report is in.

## 7a. Before and after report (required deliverable)

The P0 instrumentation is not only a go/no-go check. It is the **measuring instrument for the whole change**, and the process is not complete until it has produced a written before and after report.

### Results

These runs are on this machine. Dates, daemon commits, and the script blocks are in [`heat_session_record.md`](heat_session_record.md). The verdict for a later branch is [`complete/heat-epic-done.md`](complete/heat-epic-done.md). Raw logs stayed in `/tmp`.

HP0.4, daemon `6850d81`, switch unset. Reading median `sig25` is 0.0000. Present p50 across the five stretches is 0.3–0.5 ms and p99 is 0.7–1.1 ms. The gate passed.

HP3.7, daemon `2d8fbeb`. The quiet reading with the switch on did not get cheaper than the unset control: OCR median 3366 ms against 2899, 13.6 passes per minute against 15.4, 23 of 23 passes `full=1`, five holds. The video stretch, 85.3 s, switch on, ran 137 whole-frame passes, 96.4 per minute, one hold, OCR median 448 ms, `sig_any` median 0.9730.

P6 kept the field across an unsampled tick (`c6a6a78`). HP6.5 is one quiet reading after that repair, 120.3 s, switch on. The reason-reading row is the same day, 108.5 s, on the build that still cleared the field.

| | OCR median ms | OCR p95 ms | Passes per minute | full=1 | OCR ms per minute | sig25 median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Reason reading | 2288 | 2514 | 18.8 | 34/34 | 44253 | 0.0000 |
| HP3.7 switch on | 3366 | 3376 | 13.6 | 23/23 | 45856 | 0.0000 |
| HP6.5 | 143 | 1626 | 5.0 | 3/10 | 2932 | 0.0000 |

The 143 ms median is the crop. The three whole-frame passes on that page are 1626–1632 ms. Holds ran between them. Present p50 is 0.2 ms and p99 is 0.7 ms.

Word recall against a second full-page read of the same pixels was not counted. The 0.98 target is open. This one reading is 2932 ms of Tesseract per minute, against 44253 on the reason-reading slice. The 3× target is for the session set, and HP3.7's five stretches did not meet it. A few hours of ordinary use were not recorded. `PRESENCE_SCREEN_REGIONS` stays off.

Picture regions are HP4.5 in the same record. They do not feed Tesseract. The still picture produced no stable region.

**Procedure**
1. **Before:** with P0 in place and the whole-frame path still the default, record a baseline over the same recorded sessions used for acceptance (reading, coding, browsing, scrolling, video, plus a few hours of ordinary use). Save the raw logs and the session list.
2. **Change:** land P1 to P3 (and P4/P5 when they exist) behind the environment switch.
3. **After:** replay or repeat the same sessions with the new path on, using the **same instrumentation, thresholds and machine**. Record the whole-frame path again in the same run as a control, so drift in the machine or the sessions is visible.
4. **Report:** generate it from the logs with a script kept in the repo (`scripts/heat_baseline.py`), not by hand, so it can be rerun after later changes (the Vulkan step in section 9 reuses it). Append each run to `docs/plans/heat_session_record.md`. The raw log stays out of the repo.

**Report contents** (per session type and overall; median and p95 unless stated)
| Area | Measures |
|---|---|
| Cost | OCR ms per pass; Tesseract CPU-seconds per minute; process spawns per minute; screencopies per minute; readback bytes per second for the signals buffer |
| Change detection | fraction of cells dirty per tick; fraction of ticks with nothing dirty; fraction of passes that fell back to `Full`; full-pass safety-net triggers and what they found |
| Quality | word recall, precision and position error of the regional book against full-page output on the same frames; any words the safety net later found that regional passes had missed |
| Latency | time from a text change to it appearing in the book; age of a word at query time |
| Present loop | frame time p50 and p99 with the new passes off and on (the shader adds work to the same dispatch) |
| Picture regions (P4/P5) | regions proposed per minute, share stable long enough to encode, cache hit rate, encode ms |

**Presentation rules**
- Show before and after side by side with the control run, the number of sessions, the duration, and the commit hashes of both builds.
- Report ratios with the raw numbers beside them. Report regressions and misses as prominently as savings.
- State which figures are measured and which targets were not met. The targets in section 4.5 and elsewhere are **targets until this report exists**, and any claim of savings in later docs must cite it.
- The report's verdict feeds the next decision: ship regional OCR as the default, keep it behind the switch, or revert.

## 8. Risks and open questions
- **False negatives in change detection** (rewritten grey type, dark-theme low contrast, small fonts) are the main risk. The 30 s full pass bounds the damage; the replay set must include these cases.
- **Heat threshold drift:** the `sig` baseline and thresholds depend on capture format and scale. Test on both the dma-buf and SHM paths.
- **Heat is only as live as the overlay.** If the overlay is hidden or the capture clock slows, treat the field as stale (stamp age check) and return `Unknown`.
- **Locate and tour code assumptions** about a single coherent reading need a read-through before P3 (4.2).
- **Whether text and picture regions overlap** (screenshots of text, slides): decide per region which consumer owns it; the first version can let both read it.
- **Privacy:** the field and book hold words and signatures only. No frame leaves the daemon; the book clears on hide, as today.

## 9. After this plan: Vulkan inference (separate plan)
Only once the above is in place:
1. Probe whether an inference runtime's Vulkan device can import or share memory with the daemon's (the same kind of one-line probe as the Jetson import check).
2. If it can, feed crops from the atlas straight into the detector and recognizer. If not, read back only the dirty crops (small).
3. Spike one runtime on the PP-OCR-family models over atlas crops; compare against Tesseract on the recorded sessions from 4.5 using the same acceptance script, and add a row to the before and after report (7a) for the new engine.
4. Keep Tesseract behind the same `TextBackend` trait as the fallback.
