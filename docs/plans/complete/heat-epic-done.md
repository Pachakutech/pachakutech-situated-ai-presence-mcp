# Heat epic — headstone

Written 2026-12-24. This is the branch point for the heat work on `master`. The measurements live in [`../heat_session_record.md`](../heat_session_record.md). The concept stays [`../heat_as_shared_dependency.md`](../heat_as_shared_dependency.md), with three pointers and its original sentences. The impl tickets stay unmarked. Section 9 of the concept, Vulkan inference, stays a later plan.

A later branch starts from the commit that adds this file. `jetsons` is not this work. Its screen reader is a different `screen_text.rs`.

## What landed

| Commit | What it is |
| --- | --- |
| `580a6a0` | P0. Log the signature the shader already stores. |
| `6850d81` | P1. Publish the cell field with its frame. |
| `a2600ed` | P2. Dirty cells merge into rectangles. |
| `c4a49dc` | P3. Skip a frame the field says is clean, behind `PRESENCE_SCREEN_REGIONS=1`. |
| `2d8fbeb` | P4. Propose a still picture from terms the shader discards, behind `PRESENCE_PICTURES=1`. |
| `c6a6a78` | P6. Keep the field when this tick did not sample. |
| `ee97f34` | V1. Log when a book hit's crop disagrees. The check stays. |
| `edef3e6` | HD1. Point the concept at the tickets that replaced it. |
| `a9604d0` | HD2. Name the regional sampler in the two living docs. |
| `09786fd` | Retarget P5. Full frame on the change clock. Not started. |

The session records are `09433b5` and `ac66839` (HP0.4), `2791701` (HP4.5), `820306b` (HP3.7), and `17f8d7b` (HP6.5).

`PRESENCE_SCREEN_REGIONS`, `PRESENCE_PICTURES`, and `PRESENCE_VISION` each stay off unless an operator sets that variable to exactly `1`. None of these commits flips a default. Nothing here was pushed.

## The change clock

The paired heat field is the clock. Two stored grids, a diff, and a hold while the signature holds. A still screen keeps the last answer. OCR holds. A later detector would keep its last boxes. The avatar still sits on `grid.heat`, which is a different signal.

P6 is why the clock can hold. Before it, a capture tick that did not sample deleted the published field, so a quiet page looked unpaired and Tesseract ran again. After it, an unsampled tick leaves the field. The 500 ms and two-frame stale rules stay. A real clear still drops the field.

## What the sessions decided

HP0.4, on 2026-12-15, daemon `6850d81`, switch unset. Reading median `sig25` is 0.0000. Present p50 across the five stretches is 0.3–0.5 ms and p99 is 0.7–1.1 ms. The gate passed, so P3 and P4 were allowed to start.

HP3.7, on 2026-12-23, daemon `2d8fbeb`, one unset reading and five stretches with the regional switch on. The quiet reading did not get cheaper. OCR median went from 2899 ms to 3366 ms. Passes per minute went from 15.4 to 13.6. Five holds, and 23 of 23 published reading passes were `full=1`. Two crops happened, both during the scroll. Word recall was not counted. Three times less Tesseract time was not met. The switch stayed off. Present p50 stayed 0.3–0.4 ms and p99 stayed 0.7–1.1 ms.

The reason-reading slice, same day, switch on, showed the cause. Frames 141–1226, 108.5 s: 34 passes, all `full=1`, 20 of them `unknown` and 14 `no_pair`, OCR median 2288 ms, 44253 ms of Tesseract per minute. The field was fresh. The clear on an unsampled capture tick was the bug.

HP6.5, later the same day, daemon `c6a6a78`, one quiet reading with the switch on. The field stayed paired. Holds ran until `due_30s` or a real edit. Ten passes, 5.0 per minute, 3 of them `full=1`. OCR median 143 ms is the crop. The three whole-frame passes are 1626–1632 ms. Tesseract time is 2932 ms per minute of the frame span, beside 44253 on the reason-reading slice. The opening `field_not_paired` read is outside the slice. Word recall against a second full-frame book of the same pixels was not counted. The 0.98 target is untouched. The switch stays off. Present p50 is 0.2 ms and p99 is 0.7 ms.

One quiet reading is past the 3× target. The concept asks for that ratio on the session set: reading, coding, browsing, scrolling, and video. HP3.7's five stretches were not. This record does not make the regional path the default.

HP4.5, on 2026-12-21, daemon `2d8fbeb`, `PRESENCE_PICTURES=1`. The still picture logged no region. Seeds stayed between 49 and 72. The video logged no `stable` above 0. Reading logged `stable=1` on two lines of 1161. Present p50 is 0.3 ms and p99 is 0.7 ms. That session closed the old reading of P5, a crop of a stable picture region.

Three later pictures, on 2026-12-24, with both switches exported, still produced no region. A Golden Gate outline sat at 77 seeds. The Course of Empire canvas in `/tmp/heat-65-pictures.log` sat at 53. The pastoral scene in `/tmp/heat-65-picture-small.log` sat at 42. The hand rule refuses glyph-like cells and flat color, then asks for a 160×120 box that is 60% seed and still for five fields. Busy paint looks like type. Soft paint clears neither bar. The thresholds were not loosened. The proposer stays in the binary until the P5 commit removes it.

The change clock stays. ROI culling is the saving for Tesseract and for a later CPU crop of that shape. A full-frame detector on the GPU takes the frame. `09786fd` is that ticket, written and not started. No weights are chosen. Nothing in that commit ships pixels or class names off the machine.

## Locate

V1 counts a tint check against a hit from `queryScreenText`. The line is on the locate process's stderr:

```
[locate] verify book=1 result=agree|next_line|missing|ocr_failed
```

`agree` still tints. `next_line` still tints. `missing` still reads the window. A thrown crop still falls through to that window read, and the locate fails when the window read throws. A window photograph writes no such line. `web.ts` writes none. `scripts/verify_book.py` counts the four results. VB1 has not been run. The count does not choose a rate at which the crop could be skipped.

The daemon's 30 s full read is a different line. It already prints `reason=due_30s` beside the pass, with the new word count and the milliseconds. It does not list which words changed from the book it replaced.

## Still open

- P5, the full-frame detector. Specified in `09786fd`. Not started. The picture-seed code is still in the tree.
- P7, a pre-read hold when every dirty signature matches a different dirty cell within two cells. Specified in `heat_shared_impl.md`. Not started. Digits that change in place are outside that ticket.
- HP5.5. Present time with `PRESENCE_VISION` off and with a test double. Not run.
- VB1. A real locate log counted by `scripts/verify_book.py`. Not run.
- Word recall of 0.98, positions within 2 px, against a separate full-page read of the same pixels. Not counted.
- The 3× Tesseract target on the whole session set. One quiet reading passed. The five HP3.7 stretches did not.
- A word-by-word delta on the 30 s pass. Not a log line.
- Section 9. Vulkan inference over crops. Separate plan.

The two screencopies are still two copies. OCR does not read the overlay image. Placement still reads only `grid.heat`.
