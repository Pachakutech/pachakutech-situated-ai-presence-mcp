# Pictures: keep the terms the shader drops, then crop a still region

Implementation tickets for P4 and P5 of `heat_as_shared_dependency.md`, and the doc work those tickets turn up. Written against checkout `master` at `7e7a7ce`. P0–P3 are `heat_shared_impl.md`. Nothing here is started as code.

The picture proposer is real, and it is the first step that needs a second buffer. P0–P3 do not.

`screen_heat.comp` already computes the three terms a proposer would use, and then stores none of them. `text` is the horizontal-luma glyph weight. `color` is `clamp(sqrt(sat_var) * 5)`, the chroma spread, after `blank_highlight` has zeroed a flat tinted pane. `edge` is the coarse Sobel, after the same zeroing. The heat blend consumes them. The cell buffer keeps `heat`, `luma`, `cb` (`sig + 10`), and `cr` (mean `r - luma`). There is no separate texture-variance output. `edge` is the texture term the shader has.

The appearance atlas cannot supply the crop. `TILE` is 64. The atlas is 16 by 2 of those tiles, 1024×128, `DEVICE_LOCAL`, and `screen_patch.rs` says nothing is mapped back to the CPU. A region is scaled down to fit the tile. A picture crop starts at 160×120, which is already larger than a tile, and an encoder needs the screen pixels rather than a chrome-tinted splat patch. The desktop image the heat shader samples is `TRANSFER_DST | SAMPLED` (`overlay.rs`, `ScreenFeed`). It has no `TRANSFER_SRC`.

## Read first

- `heat_shared_impl.md`. P4 extends the field P1 publishes. It does not reuse `DirtyMap`.
- `daemon/shaders/screen_heat.comp` from the glyph weight through the four stores. The heat formula stays.
- `daemon/src/avatar/appearance.rs` `TILE`, `ATLAS_W`, `ATLAS_H`. That atlas stays the body's.
- `docs/plans/complete/cpu_skin_and_heat.md` and `avatar_pose_cost.md`. The skip in the first note did not ship. The GPU expand in the second note did. P5's rectangle sample stays out of `tick_avatar`.
- `docs/architecture.md` ingress, and `docs/situated-presence.md` on the screen-text worker. Both name the regional sampler. The default remains the whole-frame `--psm 3` pass.

## Rules every ticket inherits

The eight rules in `heat_shared_impl.md` still bind, with two departures that are the point of P4:

1. The shader file may change, and only to write the second buffer. The heat formula, the weights, the `Cell` layout, `cb = sig + 10`, and `keep_unseen`'s treatment of `luma` stay.
2. A second storage buffer is allowed. Placement still sees `HeatGrid.heat` only. The CPU still does not write the mapped cell buffer.

These stay as written there: no new `queryScreenText` key, no new MCP tool, `spawn` and the page-mode slice untouched, commits on `master` and not on `jetsons`, no rustfmt, no cargo-fix, the viseme failure left as it is.

`screen_text.rs` is untouched by P4 and by P5.

## Order

| Ticket | What lands | Commit title |
| --- | --- | --- |
| P4 | The discarded terms, and still rectangles from them. No pixels copied. | `heat: propose a still picture from terms the shader discards` |
| P5 | A full frame on the change clock, ready for a local detector. No weights. The picture-seed proposer is not the input. | `pictures: detect on a full frame when the screen changes` |
| HD1 | The concept stops describing P0–P3 as the SSBO work. | `doc: point the heat concept at the tickets that replaced it` |
| HD2 | Living docs name the regional sampler, once it exists. | `doc: describe the regional sampler once the switch exists` |
| V1 | Count crop checks that disagree with the book. The check stays. | `locate: log when the crop disagrees with the book` |

P4 starts after P1 has landed, and after the HP0.4 present baseline is on disk. The extra store sits in the same dispatch P0 measures, so a log taken after P4 cannot be the before column. P4 does not wait for P2 or P3. P5 does not wait for a stable picture region. HP4.5 showed the hand rule does not find one, and the detector takes the whole frame. HD1 can land at any time. HD2 waits for the P3 commit. V1 can land at any time, and it does not wait for P3.

---

## P4 — Propose a still picture from terms the shader discards

### Goal

Keep `text`, `color`, and `edge` for each measured cell, and publish rectangles that have looked like a still picture for five fields. No crop, no encoder, no ring of pixels.

### Decisions that bind

1. **A second buffer, one vec4 per grid cell.** `PictureTerm { text, color, edge, pad }` at `set = 0, binding = 2`, `std430`, `pad` written 0. The buffer covers `cols * rows` cells and does not cover the seat cell or the three mark slots. On a 1920×1080 desktop that is 48×27×16 = 20736 bytes. Memory is `HOST_VISIBLE | HOST_COHERENT`, mapped for the process life, the same way the heat buffer is. The descriptor pool's storage count goes from 2 to 3. `max_sets` stays 2. The seat set still binds the heat buffer alone.

2. **What is stored is the value that entered the blend.** After `blank_highlight` has multiplied `color` and `edge`, the shader writes those locals and the `text` local. A flat saturated pane has already been zeroed, which is what keeps an empty highlight from becoming a picture. Every return that happens before that store writes zeros for that cell's terms. `keep_unseen` stays a function of the `Cell` buffer. Zeroing terms does not clear `luma`, `cb`, or `cr`. A covered cell keeps its signature for the OCR skip and stops being a picture seed. Those two consumers disagree on a covered cell on purpose.

3. **The heat stores stay these four lines.**

   ```
   cells[id].heat = max(heat, 0.0);
   cells[id].luma = mean_l;
   cells[id].cb = sig + 10.0;
   cells[id].cr = mean_cr;
   ```

   Weights stay `W_TEXT` 1.0, `W_SELECT` 0, `W_EDGE` 0.04, `W_COLOR` 0.18, `W_MOTION` 1.2, `W_CHANGING` 8.0. `stamp_visible_marks` still edits the heat `Vec` only.

4. **The terms ride the P1 publish.** The same store that publishes `CellField` publishes `terms` of equal length, or publishes `None` for both when the dispatch did not write. A cols/rows change publishes `None`, then a field. Placement does not see terms. A reader clones the `Arc` and drops the mutex before it walks cells.

5. **A seed is a measured cell with low text and either chroma or edge.** `picture_seed` is pure. A cell is a seed when `luma >= 0`, `text < TEXT_MAX`, and (`color >= COLOR_MIN` or `edge >= EDGE_MIN`). `TEXT_MAX` is 0.20, the top of the shader's "no text" smoothstep. `COLOR_MIN` is 0.25. `EDGE_MIN` is 0.50. All three sit next to the function. Masked cells and all-zero terms are not seeds. A disc-center cell is not a seed. Highlight cells are not special beyond the zeros the early-out wrote.

6. **Components are 4-connected, with no dilation.** `picture_regions(terms, field)` returns cell-aligned rectangles. Cell `(col, row)` covers `[col * cell_px, (col + 1) * cell_px)` by the same for the row, clamped to the screen. A component is kept when its box is at least `MIN_W` 160 by `MIN_H` 120 and its seed fill is at least `FILL` 0.60 of the cells in that box. Fill is what drops a window frame. Rectangles that overlap or share an edge merge until stable. Output order is row-major by top, then left. More than `MAX_PICTURES` 4 keeps the four largest by area and sets capped. These constants sit next to the function. This is not `regions_since` and it does not return `Full`.

7. **Stable means five published fields of the same key, all of them still.** `STILL_FRAMES` is 5. The key is a pure hash of the sorted cell ids and each cell's `cb` bits: the same inputs produce the same key, and any id-set change or any `cb` change produces a different one. Tests compare keys for equality. A field counts toward the run when every seed cell in the component has `structure == 0` and `motion < MOTION_STILL` (0.25), using the `sig_delta` motion and structure from P0. A missing field, a cols/rows change, or a hide resets the run. The count is of published fields, which is about 0.5 s when the capture clock is 100 ms.

8. **The switch is `PRESENCE_PICTURES`.** `pictures_choice(value) -> bool` is true only for `Some("1")`. Tests pass the string. The buffer is written whenever P4 has landed, because the dispatch has no branch. The proposer runs, and the log line is emitted, only when the switch is on. Off leaves no `[pictures]` line.

9. **One log line per published field, when the switch is on.**

   ```
   [pictures] frame={engine_frame} seeds={s} regions={n} stable={k} capped={0|1} bytes={b}
   ```

   `bytes` is `cols * rows * 16`. No pixels are copied. The appearance atlas is not read and not written. `screen_text.rs` is not called.

### Acceptance

- **HP4.1** `picture_seed`: `text` 0.19 and `color` 0.25 is a seed; `text` 0.20 is not; `color` 0.249 and `edge` 0.499 is not; `edge` 0.50 and `text` 0 is a seed; `luma < 0` is not; all-zero terms are not.
- **HP4.2** Two solid 4×3 seed blocks become two rectangles of at least 160×120. A 3×2 block is dropped. A ring whose fill is under 0.60 is dropped. A diagonal gap does not bridge two components. A disc-center cell is not a seed. Overlapping rectangles merge. Five regions keep the four largest and set capped. Order is top, then left.
- **HP4.3** The same key for five still fields is stable on the fifth. The fourth is not. `motion` of 0.25 on one cell resets the run. A `cb` change resets it. A cell-set change resets it. A missing field resets it.
- **HP4.4** The shader file still contains the four `Cell` stores in decision 3, and it contains `binding = 2` for the terms buffer. The seat shader does not name that buffer. The heat `Vec` `stamp_visible_marks` tests still pass.
- **HP4.5** A session on this machine: a reading stretch, a still picture held on screen, and one video. Reading and video have no line with `stable` greater than 0. The still picture has at least one stable region. Present p50 sits beside the HP0.4 baseline. The raw log stays out of git. The script's block and the verdict are appended to `docs/plans/heat_session_record.md`. This row is not a host test.
- **HP4.6** `pictures_choice` is true only for `"1"`. Unset, empty, and `0` are false. Off runs no proposer and writes no `[pictures]` line.
- **HP4.7** `node --test test/pageFrame.test.ts` passes. The daemon suite is `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon --offline`. The viseme failure remains the only failure. `screen_text.rs` has no diff in this commit.

### Out of scope

| Left out | Why |
| --- | --- |
| Copying pixels, a crop ring, an encoder, a socket field | P5, and only after HP4.5. |
| Reusing `screen_patch` or adding `TRANSFER_SRC` to the desktop image | The atlas is 64 px and device-local. The desktop image is already sampled. |
| Sharing `DirtyMap` with the OCR rectangles | A dirty word and a still picture are different predicates. |
| Unmasking highlights | The early-out is the seating rule. Terms go to zero there; the signature stays. |
| Tuning `COLOR_MIN` and `EDGE_MIN` from a guess in the commit | HP4.5 is what moves them. The constants start where this ticket puts them. |
| `queryScreenText`, `stage.sock`, a new MCP tool | No consumer of a rectangle exists yet. |
| Starting P4 before the HP0.4 present baseline is filed | That log is the before column for this dispatch. |

### Done when

HP4.1–HP4.4, HP4.6, and HP4.7 pass, P1 is on `master`, and the HP0.4 present baseline was recorded on the shader this commit replaces. Commit titled `heat: propose a still picture from terms the shader discards`. The switch stays off unless the operator sets it. HP4.5 is the section of `docs/plans/heat_session_record.md` that decides whether P5 starts.

---

## P5 — Detect on a full frame when the screen changes

### Goal

When the paired heat field says the screen changed, sample the whole frame and hand it to a detector trait. The last detections stay until the next change. A picture does not have to sit still before it is detected. The picture-seed proposer is not the input. This commit does not choose weights. With no detector installed, the switch logs that and reads nothing back.

### Decisions that bind

1. **The trait is the seam.** `detect(&mut self, rgba: &[u8], width: u32, height: u32) -> Result<Vec<Detection>, VisionError>`. A detection is a screen rectangle, a class name, and a score. Tests install a double. Production constructs no detector. `PRESENCE_VISION=1` with nothing installed logs once `[vision] detector is not available` and does not sample the desktop. `vision_choice(value)` is true only for `Some("1")`. Tests pass the string. `PRESENCE_PICTURES` is not this switch.

2. **The change clock is the trigger.** A clean pair does not call `detect`. The detections already in the slot stay. A first field, or a pair whose diff is not clean, samples the frame. There is no five-frame still gate. Stillness of the picture is not the requirement. The permanence is the last representation, kept until the screen changes.

3. **The sample is the whole desktop view the heat dispatch already sampled.** A small compute pass writes it into a host-visible buffer. It is submitted so `gpu.draw` returns without waiting for it. The desktop image's usage flags stay `TRANSFER_DST | SAMPLED`. The dmabuf is not mapped. The appearance atlas is not a source and not a destination. The longer side is scaled to 640 when the frame is larger, the log says `scaled=1`, and each box on the slot is in screen pixels. No seed rectangle is cropped.

4. **One pass at a time, two buffers, latest wins.** A change that arrives while a pass is in flight is skipped and logs `[vision] detect skipped: busy`. The overlay is not stalled. Hide clears the buffers and the slot.

5. **The picture-seed proposer is removed.** `picture_seed`, `picture_regions`, `note_pictures`, and the terms buffer go in this commit. The shader still computes `text`, `color`, and `edge` for the heat blend. Placement still reads `grid.heat` only. OCR still reads the cell field. `PRESENCE_PICTURES` is no longer read. The HP4 picture tests leave with the proposer. The heat tests and the OCR tests stay.

6. **The slot is in-process, newest wins.** It carries `sampled_ns`, `ttl_ms` of 8000, and the detections. Field names in any later serialization are `sampledNs` and `ttlMs`, matching `stage.rs`. This commit does not write `stage.sock`, does not add a `queryScreenText` key, and does not add an MCP tool. Hide clears the slot. A detection older than 8 s is dropped on read.

7. **Pixels stay in the sample buffer.** They are not written to disk, not put in the log, and not sent on a socket. Class names stay in the slot. The log line is:

   ```
   [vision] detect ms={ms} boxes={n} scaled={0|1} held={0|1}
   ```

   `held=1` is a clean pair that kept the last boxes and did not sample. `ms` is the detect call, 0 when held.

### Acceptance

- **HP5.1** The test double is called on a changed field and returns the double's boxes. A following clean pair does not call it, and the same boxes remain. `held=1` on that pair.
- **HP5.2** `vision_choice` is true only for `"1"`. With the switch on and no detector installed, the log is `[vision] detector is not available` and the desktop is not sampled. A busy pass logs `detect skipped: busy` and does not block. Hide leaves the slot empty.
- **HP5.3** A frame whose longer side is over 640 reports `scaled=1` and a buffer within that limit. The boxes on the slot are in screen pixels. `ttl_ms` is 8000.
- **HP5.4** `picture_seed` and the terms buffer are gone. Placement still reads `grid.heat` only. `stage.rs` has no picture field and no vision field. `screen_text.rs` has no diff. `queryScreenText` gains no key. `node --test test/pageFrame.test.ts` passes. The daemon suite is run as in HP4.7, and the viseme failure remains the only failure.
- **HP5.5** Appended to `docs/plans/heat_session_record.md`: present p50 with the vision switch off and with a test double on, beside the HP0.4 and HP4.5 numbers. Detect milliseconds are recorded for the double only. The raw log stays out of git. A real model's row waits until a later ticket names the weights.

### Out of scope

| Left out | Why |
| --- | --- |
| Naming weights, vendoring a model, dlopening a library | No detector is in the tree. A later ticket names one and fills the HP5.5 model row. |
| Publishing on `stage.sock` or adding an MCP tool | Nothing reads a detection yet. |
| Putting the sample inside `gpu.draw` | Present p50 is the check that this stayed off that timeline. |
| Retuning `COLOR_MIN`, `EDGE_MIN`, or the 60% fill | Those leave with the proposer. They are not loosened into a finder. |
| Changing the OCR hold, the regions, or placement | The change clock and the avatar heat stay. |
| Vulkan OCR, section 9 of the concept | The sample buffer is the kind of read that spike would reuse. The spike stays a separate plan. |

### Done when

HP5.1–HP5.4 pass. Commit titled `pictures: detect on a full frame when the screen changes`. The switch stays off unless the operator sets it. HP5.5 is the note. Choosing weights is not this commit. HP4.5's stable-region gate does not apply. The input is the whole frame.

---

## HD1 — Point the concept at the tickets that replaced it

### Goal

A reader of `heat_as_shared_dependency.md` should not implement section 3 or the P0–P3 rows of section 7. Those rows describe a `CellSignals` buffer, a chroma column, and per-word `queryScreenText` keys. `heat_shared_impl.md` replaced them. Section 5 still asks whether the appearance atlas can hold a picture crop. This file answers that.

### Decisions that bind

Three insertions, and the original sentences stay:

- Under the section 3 heading: P0–P3 do not build this buffer. P4 writes `text`, `color`, and `edge`, as `heat_pictures_impl.md` binds.
- On the section 7 rows for P0–P3: superseded by `heat_shared_impl.md`.
- On the section 5 atlas bullet: answered, the atlas does not fit, see `heat_pictures_impl.md`.

Section 9 stays. The plan is not marked done.

### Acceptance

- **HD1.1** The three insertions are present, and section 9 is unchanged.
- **HD1.2** The diff does not touch `daemon/`, `src/`, or `test/`.

### Out of scope

Rewriting the concept into the impl tickets. Editing `docs/architecture.md` or `docs/situated-presence.md` (HD2). Marking any plan done.

### Done when

HD1.1 and HD1.2. Commit titled `doc: point the heat concept at the tickets that replaced it`.

---

## HD2 — Describe the regional sampler once the switch exists

### Goal

After the P3 commit, the two living descriptions of the sampler say what the daemon does, including that the regional path is off unless `PRESENCE_SCREEN_REGIONS=1`.

### Decisions that bind

- `docs/architecture.md` ingress, the screen-text bullet, and `docs/situated-presence.md` at the paragraph that says the sampler runs on the whole output, each gain one sentence: a clean frame can skip Tesseract when the switch is on, crops of dirty rectangles use `--psm 6`, and the default is the whole-frame `--psm 3` pass.
- The locate sentence stays: locate asks the daemon first, and the crop is read again before a tint.
- Completed plans, `greet_the_jetsons.md`, and `perception_peer.md` stay as the record of the behavior they shipped against.
- This commit does not land before the P3 commit. It does not mention picture regions. Those are off, and they have no reader.

### Acceptance

- **HD2.1** Both living docs name the switch and the default. The verify re-read is still described.
- **HD2.2** The diff is those two files only.

### Out of scope

Documenting P4 or P5 in user-facing docs. Changing locate. Editing a completed plan.

### Done when

The P3 commit is on `master`. HD2.1 and HD2.2. Commit titled `doc: describe the regional sampler once the switch exists`.

---

## V1 — Count crop checks that disagree with the book

### Goal

Count how often a tint check disagrees with a hit that came from `queryScreenText`. The check stays. This ticket does not skip it.

### What the code does

`locateStill` in `src/locate/surface.ts` asks the daemon first. A hit inside the window sets `fromMemory` and logs `locate: memory`. When `verify` is on, `verifyBox` takes a fresh `grim` of the union box and runs `ocrRect`, whose default is `--psm 6`. `cropOk` then looks at that crop.

The three outcomes are already behavior, and they stay:

- The crop holds the phrase. The tint proceeds. `method` is `screen-text-memory`.
- The crop also holds the next line. The code logs that and still tints.
- The crop does not contain the query. The code logs `locate: memory crop failed; reading the window` and reads the window with `grim`. An `ocr_failed` from the crop returns.

`src/locate/web.ts` does not read the book. Its verify compares a second photograph to the window photograph, and a missing phrase there still tints. That pair is a different count.

`test/pageFrame.test.ts` slices `locateStill` and requires the window `deps.ocr` call, then the `"3"` retry, with no `"3"` between them.

### Decisions that bind

1. **One machine-readable line, only for a book hit that reached `verifyBox`.** `verifyBookLine` returns exactly:

   ```
   [locate] verify book=1 result=agree|next_line|missing|ocr_failed
   ```

   `agree` is a passing crop. `next_line` is the hint that includes `includes the next line`. `missing` is the hint that includes `does not contain the query`. `ocr_failed` is the crop throwing. The existing prose logs stay. The line is written with `deps.log`, which is stderr.

2. **The branch after the line is the branch that exists today.** A next-line result still tints. A missing result on a book hit still clears `words` and reads the window. An `ocr_failed` still returns. A window-OCR verify (`fromMemory` false) writes no `verify book` line. `web.ts` writes none.

3. **The line sits in the verify block, after both window `deps.ocr` calls in source order.** `verifyBookLine` and its call contain neither the string `"3"` nor `--dpi`.

4. **`scripts/verify_book.py` is stdlib only.** It reads a log on stdin, ignores every other line, and prints one line: `n`, `agree`, `next_line`, `missing`, `ocr_failed`. A fixture `test/fixtures/verify_book.log` has one of each result and a decoy line. The expected counts are a comment at the top of the fixture.

5. **No threshold, and no skip.** The session count is appended to `docs/plans/heat_session_record.md`. The raw log stays out of git. It does not choose a rate at which the crop could be trusted. Repeating the count after P3 is a second section in that file, not a second code commit.

### Acceptance

- **VB1.1** `verifyBookLine` maps the four results to the four lines, and to no other spelling.
- **VB1.2** A book hit with `verify` on logs the line and then takes today's branch: next-line still returns a tint, missing still clears the book words, `ocr_failed` still fails. A hit with `verify` off logs no `verify book` line. A window read logs none.
- **VB1.3** `python3 scripts/verify_book.py < test/fixtures/verify_book.log` prints the counts named in the fixture comment.
- **VB1.4** `node --test test/pageFrame.test.ts` passes, and a test that imports `verifyBookLine` passes. The session tally is appended to `docs/plans/heat_session_record.md`. That commit is the record, not a change to the check.

### Out of scope

| Left out | Why |
| --- | --- |
| Skipping `verifyBox` when the book already holds the phrase | The count is what would justify that later. This commit keeps the check. |
| A line from `web.ts` | That verify never consulted the book. |
| Changing `cropOk`, `ocrRect`, or the page-mode slice | The crop command stays `--psm 6` by default, and the sparse retry stays `"3"`. |
| Treating `next_line` as a failure | The current code tints on that hint. The count records it as its own result. |

### Done when

VB1.1–VB1.3 and the page-frame test in VB1.4 pass. Commit titled `locate: log when the crop disagrees with the book`. VB1.4's session tally is a section of `docs/plans/heat_session_record.md`. Deciding to trust the book in place of the crop is not this commit.

---

## The change clock is the permanence

Written 2026-12-24, after the picture stretches. No model is installed. P5 is the full-frame ticket that follows from this. It is not started.

The paired heat field is a change clock. Two stored grids, a diff, and a key that holds while the signature holds. A still screen keeps the last answer: OCR holds, and a picture key stays put until its cells move. That is the object permanence this daemon already has. It is the decision to not repeat work on a screen that is the same screen. HP6.5 is the OCR evidence. A quiet reading held between two 30 s full reads, then cropped the edit, and Tesseract time fell from 44253 ms per minute on the reason-reading slice to 2932 ms per minute.

A local vision model does not inherit the rectangle cull. The hand rule was the classifier that decided which rectangle a deferred encoder would be allowed to see: glyph score under 0.20, chroma spread at least 0.25 or a coarse edge at least 0.50, a box of at least 160×120 that is 60% seed, still for five fields. The 60% cut is there to drop a window frame. Three real pictures produced no region. A fullscreen Golden Gate outline sat at 77 seeds. The Course of Empire canvas in `/tmp/heat-65-pictures.log` sat at 53. The smaller pastoral scene in `/tmp/heat-65-picture-small.log` sat at 42, about 30 above the text page around it. Busy paint looks like type to the glyph score. Soft paint clears neither texture bar. The rule is quiet on a page of text, and it does not find a painting.

ROI culling is the Tesseract saving, and the saving for a later CPU process with that same shape: a crop is cheaper than a page, and a hold is cheaper than either. A full-frame vision pass on the GPU does not get that saving. The model wants the frame, and a sparse outline throws away the context a detector uses. Once the frame is scaled to a fixed input, cutting it down to the seed cells does little for the forward pass. The change clock still decides when the pass runs. A still screen keeps the last boxes. A move, a scroll, or a video starts another full frame. The key stops moving when the screen settles, and the model stops with it.

P5 is that GPU path. Full frame in, boxes and class names out, on change, nothing shipped off the machine. It rides the change clock. The last detections stay until the next change. A picture does not have to sit still to be detected. It does not replace the paired field, the hold, or the OCR regions. The picture-seed thresholds are not a gate for V1, HD1, or HD2, and they are not loosened. The proposer is removed when P5 lands, because it is not the input. No weights are chosen in that commit. P5 is not started.

## Looked at, and not a ticket

**A shared budget scheduler** (concept section 6). Placement already runs inside the present tick, and the seat search is the small one next to the splat upload. The OCR thread already has `MIN_GAP`. P5 skips a picture pass that is still busy and says so. A scheduler that ranks placement, OCR, and pictures waits until a log shows two of those missing a budget they were given. No such budget exists.

**The avatar expand.** `cpu_skin_and_heat.md` is an analysis filed in `complete/`. Its own text says it is not a change to the daemon, and its step 1 (skip the expand when the pose matches) did not ship. `avatar_pose_cost.md` is the later note. Strategy 1 landed: `tick_avatar` calls `prepare_skin` and `AvatarExpand::record` on every visible tick, and `evaluate` plus the 4.8 MB upload run only when that dispatch is not live. Strategy 2, the exact pose compare, was left out on purpose, because the breath clip changes the spine every tick and the compare would not fire on the figure this demo shows. After the GPU path, that note calls the gate optional. P5 does not add a read of the desktop image to `tick_avatar`.

**Locate's second Tesseract** is ticket V1 above. The count is the measurement. The crop check stays until that note exists.

**The frontier stays on the citation text.** `docs/frontier_token_savings.md` counts a 100-word glass message at about 900 tokens and a 457-word message at about 4,000, and a 1920×1080 frame at about 1,100 or about 2,800 depending on the tiling rule. No ticket in this file, and none in `heat_shared_impl.md`, adds a glass reading, a crop, or a detection to an MCP tool, to `queryScreenText`, or to `stage.sock`. P3 holds `seq` so a quiet page does not look like a new reading to a local poller. P5 keeps the frame sample and the boxes in the daemon. That is the point of doing the work here.

**The present loop already skips a heat dispatch** when `pending_update` is false. `engine_frame` can still advance on the interval. P1 publishes `None` for that gap so the sampler does not trust a stale field. No second skip.

**Highlight unmasking.** A cell under the disc or a highlight is not measured, and a cell that was measured and is later covered keeps its last signature, so it looks still. The 30 s full pass in P3 bounds that hole for words. P4 zeros picture terms on the same early-out so a covered cell is not proposed as a picture. Changing the early-out would change where the figure sits.

**Focus log, leases, and a shared latent.** The 9 December summary puts those beside this work and says to measure before building. They are other sensors. They are not a reduction the heat shader already computed.
