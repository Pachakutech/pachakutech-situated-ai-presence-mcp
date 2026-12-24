# Heat field: measure the signature, then skip a clean frame

Implementation tickets for the first four steps of `heat_as_shared_dependency.md`. Written against checkout `master` at `7e7a7ce` (`screen_heat.rs`, `daemon/shaders/screen_heat.comp`, `screen_text.rs`, `overlay.rs`). The 9 December summary is `session_summary_9_dec_2026.md`.

The optimization is real, and it is smaller than the concept's shader change.

`screen_heat.comp` already reduces each measured cell to a crossing signature and stores it. `cells[id].cb = sig + 10.0`. The next dispatch reads that value back, and `changing = text * structure` is what makes rewritten grey type hot. `collect` copies only `heat` into a `Vec`. `stamp_visible_marks` edits that `Vec`. The mapped `luma`, `cb`, and `cr` stay, and the next dispatch still uses them as its baseline. A CPU diff of `cb` across captures is the dirty signal for "the letters moved," which is the Tesseract cost worth skipping. One full-frame page pass of this sampler was measured at 2.7 s (`page_for_the_frame.md`). The second screencopy is the cheap part.

`cb` is not chroma. `cr` is the mean of `r - luma`. The chroma-spread term `color` is computed and discarded. The unweighted `text` term is also discarded. A second SSBO is the picture proposer's problem, ticketed in `heat_pictures_impl.md`, not the OCR skip.

## Read first

- `heat_as_shared_dependency.md` sections 2, 4, and 7a. Section 3.1's new buffer is not these tickets.
- `page_for_the_frame.md`. The full frame stays `--psm 3`. A crop of a box stays `--psm 6`. `--dpi` stays out.
- `src/locate/core.ts` `capturedAfterSettle`. Capture start is `now - ageMs - workedMs`. A held message has to keep that sum equal to the instant the pixels were copied.
- `test/pageFrame.test.ts`. The slice from `fn ocr_frame` to `pub fn spawn` contains one `Command::new("tesseract")`, the arguments `--psm` `3` `tsv`, and neither `--dpi` nor the string `"6"`.

## What the running code does

- The heat dispatch runs on a new capture, inside the present command buffer, about ten times a second (`CAPTURE_INTERVAL` is 100 ms). The desktop image stays on the GPU.
- A cell whose center lies in either disc, or in a highlight, returns before it is measured. Its heat is 0. A cell that has never been measured stores `luma = -1`. A cell that was measured and is later covered keeps its last `luma`, `cb`, and `cr`, so it looks still.
- `GlassStamp.frame` increments when a capture arrives or the interval elapses, on the present thread, before `draw`. The sampler loads it before `next_frame`.
- The sampler is its own `WlrScreenSource`, its own thread `screen-text`, and `spawn(memory, enabled)`. It blanks the disc, writes one PPM, and runs `tesseract --psm 3 tsv` on the whole frame. `MIN_GAP` is 100 ms. `MAX_AGE` is 8 s. `publish` refuses uneven columns. Hide clears the message.
- `queryScreenText` is one coherent message: `text`, `x`, `y`, `w`, `h`, `conf`, plus `seq`, `engineFrame`, `engineFrameNow`, `ageMs`, `workedMs`, `width`, `height`. Locate and the tour keep words by those columns. Confidence stays Tesseract's 0–100. `meanConfidence` divides by 100.
- The seat shader writes `cells[SEAT]` only. It does not touch a grid cell's `cb`.

## Rules every ticket inherits

1. **Placement heat stays the blend it is.** No weight change, no change to `stamp_visible_marks`, no write into the mapped cell buffer from the CPU. The shader file is untouched through P3.
2. **`queryScreenText` gains no key.** No per-word `readFrame`, no per-word `ageMs`, no `engine` name, no confidence rescaled to 0–1.
3. **`spawn(memory, enabled)` stays.** `MIN_GAP` and `MAX_AGE` stay. The thread name stays `screen-text`.
4. **The page-mode slice stays.** A crop's `--psm 6` lives in a function placed before `fn ocr_frame`. Nothing in that function's name, and no comment before `fn ocr_frame`, contains the text `fn ocr_frame` or `pub fn spawn`.
5. **Selectors take the variable's text, not the process environment.** Tests pass the string.
6. **No second Wayland connection, no readback of the overlay image, no Vulkan inference, no new MCP tool.**
7. **These commits land on `master`.** The TensorRT reader on `jetsons` is a different `screen_text.rs`. Do not implement these tickets on that branch, and do not merge it here.
8. **Do not rustfmt. Do not cargo-fix the existing warnings. Do not weaken the viseme test.** The pre-existing failure `GLB lacks viseme_aa` stays.

## Order

| Ticket | What lands | Commit title |
| --- | --- | --- |
| P0 | Logs and a pure diff. The sampler is unchanged. | `heat: log the signature the shader stores` |
| P1 | A stamped field other threads can read. | `heat: publish the cell field with its frame` |
| P2 | Rectangles from that field. No OCR change. | `heat: dirty cells merge into rectangles` |
| P3 | Behind one switch, skip a clean frame. | `screen-text: skip a frame the field says is clean` |
| P6 | Keep the last field when this tick did not sample, and name an unpaired field. | `heat: keep the field when this tick did not sample` |
| P7 | Hold, before any copy, when every dirty signature moved by at most two cells. | `screen-text: hold a dirty field whose signatures only moved` |

P0 is the gate. A reading session whose median `sig25` is 0.40 or higher means the fallback would run almost every pass. Do not start P3 on that result. P1 and P2 can still land; they do not change the sampler. P7 starts after P6, which has landed. It does not wait for P5. It does not change the shader. The switch stays off unless set.

---

## P0 — Log the signature the shader stores

### Goal

Count, on the frames the daemon already captures, how many cells changed signature. Record OCR time and present time with the same logs. Change no pixel, no seat, and no posted reading.

### Decisions that bind

1. **The diff is pure.** `sig_delta(prev, curr) -> SigDelta` takes two slices of cell records `{luma, cb, cr}` plus `cols` and `rows`. It does not read the clock or the environment.

   A cell is **masked** when `curr.luma < 0`. A cell is **measured** otherwise. On the first pair (`prev` empty, or a different `cols`/`rows`) every measured cell is baseline: fractions are 0 and `baseline` is 1.

   When both `cb` values are greater than 5:

   - `structure = min(1, abs(cb - prev_cb) * 12)`
   - `sig_any` counts `structure > 0`
   - `sig25` counts `structure >= 0.25`
   - `sig100` counts `structure >= 1`

   When both `luma` values are `>= 0`:

   - `motion = min(1, (abs(luma - prev_luma) + abs(cr - prev_cr)) * 1.5)`
   - `motion25` counts `motion >= 0.25`

   Fractions divide by `measured`. `measured == 0` yields zeros. This is the shader's own scale (`abs(sig difference) * 12`, and the luma/cr motion term). The `+ 10` stored in `cb` cancels in the subtraction.

2. **`collect` reads the three floats it used to skip.** For each cell `i` in `cols * rows`, the mapped vec4 is `heat, luma, cb, cr` at `ptr + i*4`. The copy into `HeatGrid.heat` stays the first float only, then the stamp. The extra three floats are read into a side buffer after that, never written back. `bytes` in the log is `cols * rows * 16`. On a 1920×1080 desktop that is 48×27 cells, 20736 bytes. There is no 192×108 allocation.

3. **One heat line per collect, including the baseline frame.**

   ```
   [heat] frame={engine_frame} cols={c} rows={r} measured={m} masked={k} sig_any={a} sig25={b} sig100={d} motion25={e} bytes={n} baseline={0|1}
   ```

   Fractions print with four digits after the point. `engine_frame` is `GlassStamp.frame` at the collect. The line is built by `heat_log_line(...) -> String`, tested, then `eprintln!`'d. The existing `[placement] heat grid …` line stays, once.

4. **The present line is once a second, from a fixed ring of 64 draw durations.** `present_line(samples_ms: &[f32]) -> String` sorts a copy and emits

   ```
   [present] n={n} p50_ms={p50} p99_ms={p99}
   ```

   Nearest rank, 0-based, after sorting a copy: the index for fraction `p` is `floor(p * (n - 1))`. `p50` uses `0.50`. `p99` uses `0.99`. One digit after the point. The ring lives beside the present loop. Recording a duration does not allocate. The timed span is `gpu.draw`, which already includes the heat dispatch.

5. **OCR keeps its sentence and gains a machine line on a real pass only.**

   ```
   [screen-text] {n} words in {ms}ms (engine frame {engine_frame})
   [screen-text] pass words={n} ms={ms} engine_frame={engine_frame} w={w} h={h}
   ```

   `pass_log_line(...) -> String` builds the second. `ms` is the pass, the same number as the sentence.

6. **`scripts/heat_baseline.py` reads a daemon log on stdin and writes one block.** Python stdlib only. It ignores every line that is not one of the three prefixes above. For `sig_any`, `sig25`, `sig100`, and `motion25` it prints `n`, `median`, and `p95` from the non-baseline heat lines. Rank uses the same index as the present line: `floor(p * (n - 1))` with `p = 0.50` and `p = 0.95`. It also prints OCR `ms` as `n`, `median`, `p95`, and the present line's `p50_ms` / `p99_ms` as the medians of those once-a-second values.

### Acceptance

- **HP0.1** `sig_delta` on a two-cell pair: a `cb` step of `0.25/12` is `sig25` and not `sig100`; a step of `1/12` is `sig100`; `luma < 0` is masked and out of the denominator; an empty `prev` is `baseline` with all fractions 0; `measured == 0` stays 0.
- **HP0.2** `heat_log_line`, `present_line`, and `pass_log_line` match the formats above, including four-digit fractions and the existing sentence left intact in `screen_text.rs`.
- **HP0.3** `python3 scripts/heat_baseline.py < daemon/testdata/heat_baseline.log` prints the medians computed from that fixture. The fixture is three heat lines (one baseline), two pass lines, and two present lines, checked into the tree. The expected block is a comment at the top of the fixture.
- **HP0.4** A session on this machine, run through the script. Reading with no scroll and no video, coding, browsing, one scroll, one video. The gate is the reading session: median `sig25` and median `sig_any`. The raw log stays out of git. The script's block is appended to `docs/plans/heat_session_record.md` with the date, the commit, and the duration of each stretch. That file is its own commit. This row is not a host test.

### Out of scope

| Left out | Why |
| --- | --- |
| A second SSBO, packing `text` or chroma into the cell | P4. The shader file does not change. |
| Treating a covered cell (last `cb` frozen under the disc or a mark) as dirty | It looks still. The 30 s pass in P3 is what rereads it. |
| Changing the sampler, the switch, or `queryScreenText` | P3, and only if HP0.4's reading median `sig25` is under 0.40. |
| The before/after report of section 7a | Needs P3. P0 is the before instrument. |

### Done when

HP0.1–HP0.3 pass. Commit titled `heat: log the signature the shader stores`. HP0.4 is the first section of `docs/plans/heat_session_record.md`. The raw log stays out of the repo. P1 may land before that section exists. P3 and P4 may not: P3 reads the gate, and P4 changes the dispatch the present numbers were taken on.

---

## P1 — Publish the cell field with its frame

### Goal

Hand the sampler the same numbers P0 logs, stamped with the capture they came from, without the sampler waiting on the present thread or the present thread waiting on the sampler.

### Decisions that bind

1. **`CellField` is the side buffer plus the stamp.**

   ```rust
   struct CellSample { luma: f32, cb: f32, cr: f32 }
   struct CellField {
       engine_frame: u64,
       sampled_ns: u64,
       cols: u32,
       rows: u32,
       cell_px: u32,
       screen_w: u32,
       screen_h: u32,
       cells: Vec<CellSample>,
   }
   ```

   `sampled_ns` is `monotonic_ns()` at collect. `cells.len() == cols * rows`.

2. **The slot is `Arc<Mutex<Option<Arc<CellField>>>>`, newest wins.** The present thread builds the field, wraps it, and stores it. It does not call into the sampler. A missing dispatch (`written` absent, `note_failure`, or a new `cols`/`rows`) stores `None`. A stale field is worse than no field.

3. **P0's log stays.** It is computed from the same two fields the slot publishes (the new one and the one just replaced).

4. **Heat placement still sees only `HeatGrid`.** `take` is unchanged. The field slot is not read by `placement.rs`.

### Acceptance

- **HP1.1** Storing a field and then `None` is what a later reader observes. A reader clones the `Arc` and drops the mutex before it looks at the cells.
- **HP1.2** A `cols`/`rows` change publishes `None` for that collect (the baseline), then a field on the next one.
- **HP1.3** `HeatGrid.heat` for a fixed input is unchanged by the extra read. The stamp tests in `screen_heat.rs` still pass.

### Out of scope

| Left out | Why |
| --- | --- |
| Rectangles, dilation, the sampler | P2 and P3. |
| A channel on `presence.sock` or the stage sample | No consumer outside the process in these tickets. |

### Done when

HP1.1–HP1.3 pass. Commit titled `heat: publish the cell field with its frame`.

---

## P2 — Dirty cells merge into rectangles

### Goal

Turn a `CellField` pair into either a short list of screen rectangles, a whole-frame answer, or "no field." Pure functions. The sampler still ignores them.

### Decisions that bind

1. **The answer is an enum.**

   ```rust
   enum DirtyMap {
       Clean,
       Regions(Vec<PixelRect>),
       Full,
       Unknown,
   }
   struct PixelRect { x: i32, y: i32, w: i32, h: i32 }
   ```

   `regions_since(prev, curr, discs) -> DirtyMap`. `prev == None` is `Unknown` (the caller treats the first real frame as a full read). A `curr` with `measured == 0` is `Unknown`.

2. **A dirty cell** is a measured cell with `structure >= SIG_DIRTY`, and `SIG_DIRTY` is `0.25`, the P0 `sig25` cut. Both `cb` values must be `> 5`, same rule as `sig_delta`.

3. **Disc cells are not dirty and not part of a rectangle's requirement.** A cell whose center lies in either disc square is excluded before the component step. Highlight cells are not a special case: the shader already froze them, so they are simply not dirty. Document that in the module comment in one sentence.

4. **Dilation is one cell, 8-connected, applied to the dirty set, and it may enter a disc cell.** The component step then runs on the dilated set. Components are 8-connected. Each component becomes the bounding rectangle of its cells, in screen pixels: cell `(col, row)` covers `[col*cell_px, (col+1)*cell_px)` by `[row*cell_px, (row+1)*cell_px)`, clamped to `screen_w` × `screen_h`. Rectangles that overlap or touch, including a shared edge, merge. Repeat until stable. Order of the output is row-major by top, then left.

5. **`Full` when** the dilated set covers 40% or more of the measured cells, or the merged list has more than 6 rectangles, or one merged rectangle's area is 40% or more of `screen_w * screen_h`. `Clean` when the dirty set is empty. Otherwise `Regions`.

6. **Constants** `SIG_DIRTY` (`0.25`), `FULL_FRACTION` (`0.40`), and `MAX_RECTS` (`6`) live next to `regions_since`. A later change of `SIG_DIRTY` is that constant and the tests that name it.

### Acceptance

- **HP2.1** One dirty cell dilates to its neighbors and becomes one rectangle of three by three cells, clamped at the screen edge.
- **HP2.2** Two dirty cells with a two-cell gap stay two rectangles. The same cells one cell apart become one.
- **HP2.3** A disc cell is not a seed. A dilated neighbor may cover it. A grid of only disc cells is `Unknown` when nothing is measured, and `Clean` when the measured cells are still.
- **HP2.4** 40% of the measured cells, or a seventh rectangle, or one rectangle covering 40% of the screen, is `Full`. 39% and six rectangles stay `Regions`.
- **HP2.5** `prev == None` is `Unknown`. A `cb` step under `SIG_DIRTY` is `Clean`.

### Out of scope

| Left out | Why |
| --- | --- |
| Calling `regions_since` from `spawn` | P3. |
| Hyprland `openwindow` / workspace events | A window switch dirties enough cells to hit `Full`. The socket2 watcher stays the screensaver path. |
| Picture regions, chroma, stability over N frames | P4. |

### Done when

HP2.1–HP2.5 pass. Commit titled `heat: dirty cells merge into rectangles`.

---

## P3 — Skip a frame the field says is clean

### Goal

With `PRESENCE_SCREEN_REGIONS=1`, a clean field keeps the last reading and does not run Tesseract. Any other value, including unset, is the sampler that runs today. The posted message stays one coherent frame.

### Decisions that bind

1. **`regions_choice(value: Option<&str>) -> bool` is true only for `Some("1")`.** `spawn` reads the environment once, through that function. Tests pass the bool.

2. **Off means the current loop, byte for byte in behavior.** No field read, no hold, no crop. The P0 pass line still prints.

3. **On, the field is consulted after the enabled check and before `next_frame`.**

   | Field | Action |
   | --- | --- |
   | Slot empty, or `sampled_ns` older than 500 ms, or `engine_frame + 2 < glass.frame` | `Unknown`. Full read. |
   | `Unknown` or `Full` from `regions_since` | One `ocr_frame` (`--psm 3` on the whole frame). |
   | `Regions` | One `next_frame`, `blank_disc`, then one `--psm 6` crop per rectangle. |
   | `Clean`, a reading is already posted, and the last full read is under 30 s old | No `next_frame` and no Tesseract. Hold. |
   | `Clean` and no posted reading, or the last full read was 30 s ago or more | Full read. The 30 s clock resets on a full read only. A crop pass does not reset it. |

   The first pass after `enabled` becomes true is a full read (`src` was dropped on hide). Hide still clears the message.

4. **A crop is `ocr_crop`, defined before `fn ocr_frame`.** It writes a PPM of the rectangle only and runs `tesseract` with `--psm` `6` `tsv` and no `--dpi`. `parse_tsv` is shared. Word `x` and `y` gain the rectangle's origin. A crop that fails logs `[screen-text] crop failed: {error}` and leaves the words already inside that rectangle in place.

   After the crops that succeeded: drop every posted word whose center `(x + w/2, y + h/2)` lies in a succeeded rectangle, keep the others in order, append the new words. `publish` still requires `coherent`. The new reading's `width` and `height` are the capture's, `engine_frame` is the value loaded before `next_frame`, `at` is `Instant::now()`, `worked` is the time from the start of `next_frame` to publish, `seq` increments.

5. **A hold does not increment `seq`.** `TextMemory::hold(now, captured_at)` sets `at = now` and `worked = now - captured_at` on the posted reading. `captured_at` is the `Instant` just before the `next_frame` that produced these words, and it does not move on a hold. Then `ageMs + workedMs` stays the age of those pixels, which is what `capturedAfterSettle` subtracts. At most one hold line per second:

   ```
   [screen-text] hold words={n} pixel_age_ms={worked} engine_frame={engine_frame}
   ```

6. **A full read replaces the book.** `captured_at` moves to that copy. `seq` increments. Crops do not move `captured_at` backward: `captured_at` moves to this copy as well, because the pixels were just taken. Words outside the rectangles survived from the previous reading; their boxes are still from that older copy. That is accepted. The settle clock follows the new copy, so a scroll that produced rectangles waits out `worked` of this pass, the same way a full pass does today.

7. **The frame size must match the field.** `frame.width != screen_w` or `frame.height != screen_h` falls back to `ocr_frame` for that pass and logs `[screen-text] field size {fw}x{fh}; reading the whole frame` once until the sizes match again.

8. **Logs for a regional pass,** in addition to the sentence and the P0 pass line (the pass line's `ms` is this pass, crops included):

   ```
   [screen-text] regions n={n} fraction={f} full={0|1}
   ```

   `fraction` is the dilated-cell fraction when it was computed, else `1` for a size fallback. Four digits.

### Acceptance

- **HP3.1** `regions_choice` is true only for `"1"`. Unset, empty, `0`, and `tesseract` are false.
- **HP3.2** A clean field with a posted reading and a fresh full-read clock calls neither the frame source nor Tesseract. `seq` is unchanged. After the hold, `worked` equals the time since `captured_at`, and `at` is the hold's now.
- **HP3.3** A `Regions` result with one rectangle drops only words whose centers lie inside it, appends the crop's words offset by the rectangle origin, and stays coherent. A failed crop keeps the old words in that rectangle.
- **HP3.4** `Full`, `Unknown`, a stale field (500 ms, or `engine_frame` behind by more than 2), a size mismatch, no posted reading, and a 30 s full-read clock each take `ocr_frame` once. A crop pass does not reset that clock.
- **HP3.5** The slice `fn ocr_frame` .. `pub fn spawn` still has one Tesseract command, `--psm` `3` `tsv`, no `--dpi`, and no `"6"`. `ocr_crop` is above `fn ocr_frame`. `MIN_GAP` and `MAX_AGE` are unchanged.
- **HP3.6** `node --test test/pageFrame.test.ts` passes. The daemon suite is run with `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon --offline`. The viseme failure remains the only failure.
- **HP3.7** Session report, after HP0.4, with the switch on for the same kinds of session, plus one control stretch with the switch off in the same run. The script grows a side-by-side block: OCR ms median and p95, passes per minute, fraction of passes that were `full=1`, and median `sig25`. Word recall against a full-frame pass on the same pixels is a recorded number, not a host assertion. The target in the concept (0.98 recall, 3× less Tesseract time on a quiet session) is a target until this report exists. The block is appended to `docs/plans/heat_session_record.md`. That commit is the record. It is not the P3 code commit, and it does not flip the default.

### Out of scope

| Left out | Why |
| --- | --- |
| Starting P3 when HP0.4 reading median `sig25` is 0.40 or higher | The fallback would be the common path. Stop and report. |
| New `queryScreenText` columns, confidence in 0–1, an `engine` field | Locate and the tour consume the columns that exist. The hold keeps `capturedAfterSettle` honest without a new key. |
| psm 6 on the whole frame, `--dpi`, a second recognizer, linking libtesseract | `page_for_the_frame.md`. |
| Skipping the screencopy by cropping the overlay's dmabuf | The sampler keeps its own SHM copy. A clean field skips that copy. A dirty field still takes it once. |
| Unmasking highlights in the shader, the picture proposer, Vulkan OCR | P4 and P5 are `heat_pictures_impl.md`. Vulkan OCR stays section 9 of the concept. |
| `jetsons` / `PRESENCE_SCREEN_TEXT=trt` | Another branch's reader. Regions apply to this Tesseract sampler. |
| A stacked-crop image, one Tesseract process for many rectangles | Later, if HP3.7 shows spawn overhead dominating the crop time. |
| Marking the concept plan done | P4 and P5 are not started. |

### Done when

HP3.1–HP3.6 pass, and HP0.4's reading median `sig25` was under 0.40. Commit titled `screen-text: skip a frame the field says is clean`. The switch stays off unless the operator sets it. HP3.7 is the report the concept's section 7a asked for, appended to `docs/plans/heat_session_record.md`, and it is what decides whether the switch becomes the default. That decision is not this commit.

---

## P6 — Keep the last field when this tick did not sample

### Goal

A still page stays on quiet pairs. `PRESENCE_SCREEN_REGIONS=1` already consults the heat field. On `/tmp/heat-37-reason-reading.log` (frames 141–1226, 108.5 s, switch on) that consultation fell through to the whole frame 34 times: 14 `no_pair` and 20 `unknown`. Thirteen holds ran, each for under a second, and the next published pass was a whole frame again. Measured `sig25` was 0.0000 at the median and at the 95th percentile. The two lines that moved were frame 1185 (`sig25=0.0008`) and frame 1209 (`sig25=0.0015`), after the last pass had already been sent. The clear is `note_frame_advanced`: `draw` collects, and a capture tick that recorded no new grid then deletes the field it just stored.

The whole-frame fallback stays the right default when the predecessor is missing. This ticket stops manufacturing that miss on a tick that merely advanced the capture counter. The empty-slot token on that log was `no_pair`. An empty slot is now `no_field_found`.

### Decisions that bind

1. **`note_frame_advanced` does not drop the published field.** A capture tick that elapsed `CAPTURE_INTERVAL` without recording a heat dispatch leaves the slot as `collect` stored it. `engine_frame` and `sampled_ns` stay the values from that collect. They are not rewritten to the frame that is about to increment. The sampler already full-reads a sample older than 500 ms or more than 2 frames behind the glass. That rule stays.

2. **These clears stay.** `note_failure`, `record` on a zero-size view, a `pending_update` whose `capture_view()` is `None`, and a `cols`/`rows` change still store `None`. `collect` with nothing written still returns without touching the slot.

3. **The regions line splits `DirtyMap::Unknown`.** The enum stays, so HP2.3 and HP2.5 still say `Unknown`. The log token `unknown` is retired. `plan_regions` reaches this split only after the due and stale checks, which still win:

   | Cause inside `region_read` | `reason` | Pass |
   | --- | --- | --- |
   | `prev` is `None` | `field_not_paired` | Whole frame. `n=0`, `fraction=1.0000`. |
   | `cols`, `rows`, or cell-length differ | `shape` | Whole frame. `n=0`, `fraction=1.0000`. |
   | No cell has `luma >= 0` | `unmeasured` | Whole frame. `n=0`, `fraction=1.0000`. |

   An empty slot logs `no_field_found`. `field_not_paired` is one stored field with no predecessor. A quiet pair is two stored fields and a clean diff, and it may follow another quiet pair.

4. **Comments that describe the old clear are updated in the same commit.** That is the comment on `collect` about `note_frame_advanced`, the comment on `note_frame_advanced`, and the comment in `overlay.rs` immediately above `note_heat_frame_advanced`.

### Acceptance

- **HP6.1** After a field is stored, `note_frame_advanced` with nothing written leaves `load()` as that field, with the same `engine_frame` and `sampled_ns`. The next same-shape `observe` is not a baseline. The body of `fn note_frame_advanced`, through the start of the next function, does not contain `invalidate_field`.
- **HP6.2** `note_failure`, a zero-size `record`, and a shape change still leave the slot empty. The next same-shape grid is a baseline.
- **HP6.3** `plan_regions` on `(None, curr)` for a fresh sample logs `field_not_paired`. A shape mismatch logs `shape`. A pair with no measured cell logs `unmeasured`. An empty slot logs `no_field_found`. A fresh quiet pair is `Hold`, and the next fresh quiet pair is `Hold` again. A sample older than 500 ms, including one whose predecessor is missing, still logs `stale_age` before the unpaired name.
- **HP6.4** `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon screen_text::tests::hp3_ --offline` and the `screen_heat::` tests pass. The page-mode slice still has one `--psm 3` command. The viseme failure remains the only daemon-suite failure. 44 warnings stay. No rustfmt, no cargo-fix.
- **HP6.5** One steady reading on a release build of this commit, `PRESENCE_SCREEN_REGIONS=1`, `PRESENCE_PICTURES` unset, sliced with `start=$(wc -l)` / `end=$(wc -l)` / `sed` into a new `/tmp` name. The existing `heat-37*` and `heat-hp45*` files stay. The record goes in `docs/plans/heat_session_record.md` as its own commit. A still page should be `field_not_paired` once, then holds, until the bottom line changes (`reason=crop`) or the 30 s clock fires (`due_30s`). That session decides nothing about the default. It is not this commit.

### Out of scope

| Left out | Why |
| --- | --- |
| Widening 500 ms or the 2-frame stale rule | A field that is actually old should still full-read. |
| Restamping `engine_frame` when the counter ticks | The stamp is the collect that wrote the grid. |
| Flipping `PRESENCE_SCREEN_REGIONS` to the default | HP6.5 is the measurement. The switch stays off unless set. |
| Picture constants, P5, `PRESENCE_PICTURES` | `store(None)` will no longer run on an unsampled tick, so a picture run is not reset there. Retuning that proposer is a different ticket. |
| Cropping the overlay dmabuf, Vulkan OCR | P3's out-of-scope rows still hold. |

### Done when

HP6.1–HP6.4 pass. Commit titled `heat: keep the field when this tick did not sample`. The switch stays off unless the operator sets it. HP6.5 is a later commit in `docs/plans/heat_session_record.md`.

---

## P7 — Hold a dirty field whose signatures only moved

### Goal

A short move of glyphs the daemon already measured should keep the posted book. `plan_regions` decides before any copy. Today a dirty cell is a crop, and enough dirty cells are a whole frame. A row that shifts by one cell, or a table that swaps two neighboring rows, dirties every cell whose crossing signature changed, and Tesseract runs again on letters it already read.

The test is host-side, on the two `CellField`s `plan_regions` already holds. A dirty cell is explained when its current `cb` matches a different dirty cell's previous `cb` within two cells. When every dirty cell is explained that way, by a distinct donor, the pass holds. Digits that change in place do not match a neighbor, and this ticket does not hold for them.

### Decisions that bind

1. **The function is `reordered_field(prev, curr, discs) -> bool`.** It sits beside `region_read` in `screen_heat.rs`. `DirtyMap` and `region_read`'s result stay as P2 and P6 defined them. The shader file is untouched. The field is already on the host. There is no new GPU kernel.

2. **A dirty seed is the P2 seed.** Measured (`luma >= 0`), both `cb` values `> 5`, `cell_structure >= SIG_DIRTY` (`0.25`), and the cell center is not in a disc. Disc centers are neither claimants nor donors. Dilation is not part of this set.

3. **A match uses the same step as `cell_structure`.** Donor `j` explains claimant `i` when `i != j`, both are dirty seeds, the Chebyshev distance in cells is at most `MOVE_RADIUS`, and `((curr[i].cb - prev[j].cb).abs() * 12.0) < SIG_DIRTY`. The donor's previous sample is measured (`prev[j].luma >= 0` and `prev[j].cb > 5`). A step of exactly `SIG_DIRTY` is dirty and is not a match. `MOVE_RADIUS` is `2`, next to `SIG_DIRTY`. On a 40 px cell that is 80 px. A move of three cells or more keeps today's crop or whole frame.

4. **The assignment is injective.** Every dirty seed has its own donor. One previous signature does not explain two claimants. Zero dirty seeds returns false, so a clean pair stays `Hold` and does not take this reason. One unexplained seed returns false, and today's `Regions` or `Full` stands. True means there is at least one dirty seed and every one of them is assigned.

5. **Due, stale, and an unusable pair still win.** `plan_regions` consults `reordered_field` only after those checks, and only when `region_read` returned `Regions` or `Full`. `due_unposted`, `due_unstamped`, `due_30s`, `stale_age`, `stale_frame`, `no_field_found`, `field_not_paired`, `shape`, and `unmeasured` stay whole-frame reads. A clean pair stays `Hold`.

6. **A true result is `Plan::Reorder`, and the service treats it as a hold.** No capture, no Tesseract, `seq` unchanged, `last_full` unchanged. `memory.hold` runs as it does for `Hold`. A missing `captured_at` is still `reason=no_capture` and a whole frame. The fraction on the plan is the dilated fraction `region_read` already computed. The log, on the same one-second gate as the hold line, is:

   `[screen-text] regions n=0 fraction={fraction:.4} full=0 reason=reordered age_ms={age_ms} frame_gap={frame_gap}`

   The existing hold line is printed in that same gated moment. `due_30s` still reads the whole frame, because this hold does not stamp `last_full`. The switch-off path returns `read_frame` before `plan_regions` and never logs `reason=reordered`.

### Acceptance

- **HP7.1** Two dirty neighbors, Chebyshev distance 1. The second cell's current `cb` is a copy of the first cell's previous `cb`, and the first cell's current `cb` is a copy of the second cell's previous `cb`. `reordered_field` is true.
- **HP7.2** The HP7.1 swap at Chebyshev distance 2 is true. The same swap at distance 3 is false.
- **HP7.3** Two dirty claimants whose only match is one donor are false.
- **HP7.4** A dirty cell whose new `cb` matches no dirty cell inside the radius is false. A step built as `SIG_DIRTY / 12.0`, the P2 dirty construction, does not count as a match.
- **HP7.5** `plan_regions` keeps `due_30s`, `stale_age`, `no_field_found`, `field_not_paired`, `shape`, and `unmeasured` as whole-frame reads on a pair that would otherwise assign. A clean pair stays `Hold`. A `Full` pair that assigns is `Reorder`, and its fraction is the dilated fraction. A `Regions` pair with one unexplained seed stays the crop `region_read` already returned.
- **HP7.6** `service_pass` on `Reorder` does not call the OCR callback, does not copy a frame, does not bump `seq`, and does not set `last_full`. The gated log contains `reason=reordered`, `n=0`, and `full=0`. With the switch unset, the pass is `read_frame` and the log has no `reason=reordered`. The page-mode slice from `fn ocr_frame` to `pub fn spawn` still has one `--psm 3` command and does not contain `"6"`. `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon screen_heat:: --offline` and `screen_text::tests::hp3_` pass, along with the new tests. The viseme failure remains the only daemon-suite failure. 44 warnings stay. No rustfmt, no cargo-fix.
- **HP7.7** Not this commit. Two stretches on a release build of this commit, `PRESENCE_SCREEN_REGIONS=1`, `PRESENCE_PICTURES` unset, sliced into new `/tmp` names. The existing `heat-37*`, `heat-hp45*`, and `heat-65*` files stay. One stretch is a move of about one row. One stretch adds a sentence on an otherwise still page. The record is its own commit in `docs/plans/heat_session_record.md`. The short move should log `reason=reordered` and keep the posted book until `due_30s` or a dirty cell the assignment cannot explain. The new sentence should still crop or read the whole frame. The session does not change the default.

### Out of scope

| Left out | Why |
| --- | --- |
| Digits that change in place, as in htop | The new signature matches nothing nearby, so the assignment fails and today's read stands. Comparing the posted word book is a later ticket. |
| A 95% token overlap, and a backoff clock that grows toward 30 s | This hold already waits out `due_30s`. The word-book ticket is where a partial overlap would be defined. |
| Raising `MOVE_RADIUS` past 2 | A faster move keeps today's crop or whole frame. The radius is two cells, not a fling. |
| A glyph admitter, or a backoff on a hot region that returns no words | Different signals. Neither is specified here. |
| Flipping `PRESENCE_SCREEN_REGIONS` to the default | HP7.7 is the measurement. The switch stays off unless set. |
| A GPU sort, a shader change, or a readback of the overlay image | The two fields are already on the host. P3's ban on a second screencopy stays. |
| `DirtyMap`, `SIG_DIRTY`, `FULL_FRACTION`, `MAX_RECTS` | P2's cuts stay. This ticket adds a hold in front of `Regions` and `Full`. It does not retune them. |
| P5 and the picture constants | The proposer is not the input. Placement still reads `grid.heat` only. |

### Done when

HP7.1–HP7.6 pass. Commit titled `screen-text: hold a dirty field whose signatures only moved`. The switch stays off unless the operator sets it. HP7.7 is a later commit in `docs/plans/heat_session_record.md`.
