# Heat session record

The measured results of the heat tickets. Each section is appended after a session on this machine, from the script named in that section, with the date, the commit the daemon was built from, and how long each stretch ran.

HP0.4, HP3.7, HP4.5, and HP6.5 have been run. The other sections have not. The epic verdict is [`complete/heat-epic-done.md`](complete/heat-epic-done.md).

The raw daemon log stays out of the repo. A full log can carry whatever else the process printed during the stretch. The committed record is the script's block and the verdict, not the log. Screen words are not copied into this file.

## What a session is

The operator runs the daemon and uses the machine. The stretches are separate, and each one is labeled:

| Stretch | What happens |
| --- | --- |
| Reading | A page of text, no scroll and no video. |
| Coding | An editor session. |
| Browsing | Ordinary browsing. |
| Scroll | One scroll through a page. |
| Video | One playing video. |
| Still picture | A picture held on screen. Used from HP4.5 on. |

Host tests do not fill these rows. A median copied from a fixture is not a session.

## HP0.4 — before

Run on 2026-12-15. Daemon commit `6850d81` (`heat: publish the cell field with its frame`). The release binary was staged at 21:27 and is identical to `daemon/target/release/presence-daemon`. The shader is still the P0 shader. P3 was off, so every pass is the whole frame. The raw logs stayed in `/tmp` and are not in this repo.

Duration is the span of `[heat]` `frame` values divided by 10, the capture counter's 100 ms step. `[present]` prints one line a second and covers a shorter stretch than that span. About half of the `[heat]` lines are `baseline=1`. They alternate with the measured lines, and the script leaves them out. The blocks below are the measured lines.

The reading stretch is the gate. Median `sig25` at or above 0.40 means P3 does not start. Present `p50_ms` and `p99_ms` from this section are the baseline later rows sit beside.

Script: `scripts/heat_baseline.py`.

### Reading — 60.4 s

```
heat n=176
sig_any median=0.0000 p95=0.0000
sig25 median=0.0000 p95=0.0000
sig100 median=0.0000 p95=0.0000
motion25 median=0.0000 p95=0.0000
ocr n=11 median_ms=3942 p95_ms=3992
present n=44 p50_ms=0.3 p99_ms=0.7
```

### Coding — 91.2 s

```
heat n=246
sig_any median=0.0023 p95=0.0540
sig25 median=0.0000 p95=0.0023
sig100 median=0.0000 p95=0.0000
motion25 median=0.0000 p95=0.0000
ocr n=23 median_ms=2988 p95_ms=3570
present n=66 p50_ms=0.4 p99_ms=0.9
```

### Browsing — 134.3 s

```
heat n=353
sig_any median=0.0502 p95=0.3287
sig25 median=0.0000 p95=0.0756
sig100 median=0.0000 p95=0.0031
motion25 median=0.0000 p95=0.0355
ocr n=54 median_ms=2069 p95_ms=2907
present n=97 p50_ms=0.4 p99_ms=0.9
```

### Scroll — 37.6 s

```
heat n=102
sig_any median=0.1258 p95=0.1883
sig25 median=0.0409 p95=0.0810
sig100 median=0.0000 p95=0.0031
motion25 median=0.0000 p95=0.0093
ocr n=17 median_ms=1537 p95_ms=1772
present n=27 p50_ms=0.4 p99_ms=1.0
```

### Video — 158.4 s

```
heat n=488
sig_any median=0.7747 p95=0.9807
sig25 median=0.1073 p95=0.1852
sig100 median=0.0108 p95=0.0247
motion25 median=0.0123 p95=0.0872
ocr n=157 median_ms=619 p95_ms=1167
present n=120 p50_ms=0.5 p99_ms=1.1
```

### Verdict

Reading median `sig25` is 0.0000 and median `sig_any` is 0.0000. Both are under 0.40, so P3 may start. Present p50 across the five stretches is 0.3–0.5 ms and p99 is 0.7–1.1 ms. That is the before column for P4, so P4 may start. P4 does not wait for P2 or P3.

## HP3.7 — regional OCR, on and off

Run on 2026-12-23. Daemon commit `2d8fbeb`. The staged release binary is the one from 2026-12-21 19:15 and matches `daemon/target/release/presence-daemon`. `PRESENCE_PICTURES` was unset. The control reading stretch left `PRESENCE_SCREEN_REGIONS` unset. The other five stretches set it to `1`. The raw logs stayed in `/tmp` and are not in this repo. Word recall against a full-frame pass on the same pixels was not counted.

Duration is the span of `[heat]` `frame` values divided by 10. `[present]` writes one line a second. Those counts are 83, 75, 88, 85, 97, and 64, in the order below.

`scripts/heat_baseline.py` produced the blocks. It does not read `[screen-text] regions` or `[screen-text] hold`. Passes per minute are the pass count divided by that duration. `full=1` is counted on the regions lines. The control has no regions line. On that path every pass reads the whole frame.

A regions line `n=0 fraction=1.0000 full=1` is the sampler's whole-frame line for a due full read, a missing field, or a stale field. A whole-frame line with another fraction means the field was read and the map was full or unknown. `full=0` is a crop.

### Control reading, switch unset — 112.7 s

```
heat n=347
sig_any median=0.0000 p95=0.0000
sig25 median=0.0000 p95=0.0000
sig100 median=0.0000 p95=0.0000
motion25 median=0.0000 p95=0.0000
ocr n=29 median_ms=2899 p95_ms=2963
present n=83 p50_ms=0.3 p99_ms=0.8
```

29 passes, 15.4 per minute. Holds 0. Regions lines 0.

### Reading, switch on — 101.8 s

```
heat n=317
sig_any median=0.0000 p95=0.0000
sig25 median=0.0000 p95=0.0000
sig100 median=0.0000 p95=0.0000
motion25 median=0.0000 p95=0.0000
ocr n=23 median_ms=3366 p95_ms=3376
present n=75 p50_ms=0.3 p99_ms=0.8
```

23 passes, 13.6 per minute. Holds 5. Regions lines 23, all `n=0 fraction=1.0000 full=1`. Fraction `full=1` is 23/23.

### Coding, switch on — 119.0 s

```
heat n=334
sig_any median=0.0015 p95=0.2515
sig25 median=0.0000 p95=0.0386
sig100 median=0.0000 p95=0.0000
motion25 median=0.0000 p95=0.0008
ocr n=43 median_ms=1987 p95_ms=2912
present n=88 p50_ms=0.4 p99_ms=1.0
```

43 passes, 21.7 per minute. Holds 4. Regions lines 43. Forty-one are `n=0 fraction=1.0000 full=1`. The other two are whole-frame reads with a measured fraction, `n=0 fraction=0.0741 full=1` and `n=0 fraction=0.2508 full=1`. Fraction `full=1` is 43/43.

### Browsing, switch on — 130.9 s

```
heat n=383
sig_any median=0.0000 p95=0.0000
sig25 median=0.0000 p95=0.0000
sig100 median=0.0000 p95=0.0000
motion25 median=0.0000 p95=0.0000
ocr n=65 median_ms=1436 p95_ms=1494
present n=97 p50_ms=0.3 p99_ms=0.7
```

65 passes, 29.8 per minute. Holds 17. Regions lines 65, all `n=0 fraction=1.0000 full=1`. Fraction `full=1` is 65/65.

### Scroll, switch on — 118.6 s

```
heat n=301
sig_any median=0.0046 p95=0.3573
sig25 median=0.0000 p95=0.1397
sig100 median=0.0000 p95=0.0085
motion25 median=0.0000 p95=0.0694
ocr n=47 median_ms=1755 p95_ms=2770
present n=85 p50_ms=0.4 p99_ms=1.1
```

47 passes, 23.8 per minute. Holds 12. Regions lines 47. Forty-four are `n=0 fraction=1.0000 full=1`. One is `n=0 fraction=0.3519 full=1`. Two cropped:

```
[screen-text] regions n=5 fraction=0.3233 full=0
[screen-text] regions n=1 fraction=0.0193 full=0
```

Fraction `full=1` is 45/47. The file is `/tmp/heat-37-scrolling.log`.

### Video, switch on — 85.3 s

```
heat n=262
sig_any median=0.9730 p95=0.9807
sig25 median=0.1505 p95=0.2207
sig100 median=0.0100 p95=0.0278
motion25 median=0.0340 p95=0.1096
ocr n=137 median_ms=448 p95_ms=545
present n=64 p50_ms=0.4 p99_ms=0.9
```

137 passes, 96.4 per minute. Holds 1. Regions lines 137, all `full=1`. Eighty-four are `n=0 fraction=1.0000 full=1`. The other 53 are whole-frame reads with a measured fraction, from 0.1103 to 0.6620, and `n=0`. Fraction `full=1` is 137/137.

### Side by side

Reading is the pair. The control is the unset switch. The other row is the same kind of stretch with the switch on.

| | OCR median ms | OCR p95 ms | Passes per minute | full=1 | sig25 median |
| --- | ---: | ---: | ---: | ---: | ---: |
| Control, unset | 2899 | 2963 | 15.4 | every pass | 0.0000 |
| Switch on | 3366 | 3376 | 13.6 | 23/23 | 0.0000 |

### Verdict

The quiet reading stretch did not get cheaper. Median OCR time went from 2899 ms to 3366 ms, and passes per minute went from 15.4 to 13.6. Five holds skipped a pass. None of the 23 published reading passes cropped. Across all five switch-on stretches, two passes cropped, both during the scroll. Word recall was not counted, so the 0.98 target is untouched. Three times less Tesseract time was not met.

The switch stays off. This record does not make `PRESENCE_SCREEN_REGIONS` the default. Present p50 stayed 0.3–0.4 ms and p99 stayed 0.7–1.1 ms.

## HP4.5 — still pictures

Run on 2026-12-21. Daemon commit `2d8fbeb` (`heat: propose a still picture from terms the shader discards`). The release binary was staged at 19:15 and is identical to `daemon/target/release/presence-daemon`. The process was restarted at 19:16 with `PRESENCE_PICTURES=1`. `PRESENCE_SCREEN_REGIONS` was unset. `COLOR_MIN` stayed 0.25 and `EDGE_MIN` stayed 0.50. The raw logs stayed in `/tmp` and are not in this repo.

Duration is the span of `[heat]` `frame` values divided by 10, the same rule as HP0.4. `[present]` writes one line a second. Those counts are 131, 61, and 121, so that clock covers less of each stretch than the frame span.

A scrolled reading pass and a thumbnail picture pass were discarded. The slices below are the page left still, the fullscreen picture, and the fullscreen video.

Reading and video should show no line with `stable` greater than 0. The still picture should show at least one stable region. Present p50 sits beside the HP0.4 number. A still picture with no stable region, or a video line with `stable` greater than 0, means P5 does not start.

Script: `scripts/heat_baseline.py`. Picture counts are from the `[pictures]` lines in the same slices. The script does not read those lines.

### Reading — 179.5 s

```
heat n=525
sig_any median=0.0000 p95=0.0015
sig25 median=0.0000 p95=0.0000
sig100 median=0.0000 p95=0.0000
motion25 median=0.0000 p95=0.0000
ocr n=98 median_ms=1318 p95_ms=1555
present n=131 p50_ms=0.3 p99_ms=0.7
```

1161 picture lines. 1159 are `stable=0`. Two are `stable=1`, both `seeds=89 regions=1`:

```
[pictures] frame=11549 seeds=89 regions=1 stable=1 capped=0 bytes=20736
[pictures] frame=11550 seeds=89 regions=1 stable=1 capped=0 bytes=20736
```

The picture line before that pair and the next one are `stable=0` with the same 89 seeds. 521 picture lines have `regions=0` and 640 have `regions=1`.

### Still picture — 82.7 s

```
heat n=245
sig_any median=0.0000 p95=0.0069
sig25 median=0.0000 p95=0.0008
sig100 median=0.0000 p95=0.0000
motion25 median=0.0000 p95=0.0000
ocr n=130 median_ms=377 p95_ms=956
present n=61 p50_ms=0.3 p99_ms=0.7
```

537 picture lines. Every one is `regions=0` and `stable=0`. Seeds stayed between 49 and 72.

### Video — 163.6 s

```
heat n=455
sig_any median=0.9606 p95=0.9799
sig25 median=0.0471 p95=0.1250
sig100 median=0.0008 p95=0.0085
motion25 median=0.0617 p95=0.4174
ocr n=298 median_ms=300 p95_ms=1457
present n=121 p50_ms=0.3 p99_ms=0.7
```

1046 picture lines. Every one is `stable=0`. `regions=0` on 962 lines, `regions=1` on 77, and `regions=2` on 7. Seeds ran from 5 to 191.

### Verdict

Reading logged `stable=1` on two lines, so that clause is not met. The still picture logged no region, so it has no stable region and that clause is not met. The video logged no line with `stable` greater than 0, so that clause is met. Present p50 is 0.3 ms and p99 is 0.7 ms on all three stretches, beside the HP0.4 baseline of p50 0.3–0.5 ms and p99 0.7–1.1 ms.

P5 does not start. A still-picture stretch with no stable region means the crop would run on the wrong rectangles. The constants stay where P4 put them.

## HP6.5 — the field stays across a quiet reading

Run on 2026-12-23. Daemon commit `c6a6a78` (`heat: keep the field when this tick did not sample`). The release binary was staged at 21:30 and is identical to `daemon/target/release/presence-daemon`. `PRESENCE_SCREEN_REGIONS=1`. `PRESENCE_PICTURES` was unset. The raw log stayed in `/tmp/heat-65-reading.log` and is not in this repo. The `heat-37*` and `heat-hp45*` files were left in place.

Duration is the span of `[heat]` `frame` values divided by 10. `[present]` writes one line a second. That count is 89, against a 120.3 s frame span.

`scripts/heat_baseline.py` produced the block. It does not read `[screen-text] regions` or `[screen-text] hold`, and it leaves `baseline=1` lines out of the signature medians. This slice has no `baseline=1` line. Passes per minute are the pass count divided by that duration. OCR milliseconds per minute are the sum of the pass `ms` values, divided by the same duration, times 60.

The before is `/tmp/heat-37-reason-reading.log`, the same day, switch on, on the build that still cleared the field. HP3.7's switch-on reading is the earlier row, from `2d8fbeb`, before the reason token.

### Reading, switch on — 120.3 s

Frames 951–2154. Span 1203.

```
heat n=790
sig_any median=0.0000 p95=0.0000
sig25 median=0.0000 p95=0.0000
sig100 median=0.0000 p95=0.0000
motion25 median=0.0000 p95=0.0000
ocr n=10 median_ms=143 p95_ms=1626
present n=89 p50_ms=0.2 p99_ms=0.7
```

790 heat lines, all `baseline=0`. The reason-reading slice had 380 of 707 on `baseline=1`. Nine paired lines moved. Frame 953 is `sig_any=0.2801` `sig25=0.0409`. The other eight are at or under `sig25=0.0015`, and seven of those sit at the end of the slice.

10 passes, 5.0 per minute. The pass `ms` values sum to 5878, which is 2932 ms per minute of the frame span. Holds 87. Regions lines 10. Fraction `full=1` is 3/10.

```
[screen-text] regions n=0 fraction=0.2006 full=1 reason=full age_ms=89 frame_gap=1
[screen-text] regions n=0 fraction=1.0000 full=1 reason=due_30s age_ms=114 frame_gap=0
[screen-text] regions n=0 fraction=1.0000 full=1 reason=due_30s age_ms=86 frame_gap=0
[screen-text] regions n=1 fraction=0.0046 full=0 reason=crop age_ms=10 frame_gap=0
[screen-text] regions n=1 fraction=0.0046 full=0 reason=crop age_ms=97 frame_gap=0
[screen-text] regions n=1 fraction=0.0062 full=0 reason=crop age_ms=6 frame_gap=0
[screen-text] regions n=1 fraction=0.0062 full=0 reason=crop age_ms=149 frame_gap=2
[screen-text] regions n=1 fraction=0.0046 full=0 reason=crop age_ms=71 frame_gap=0
[screen-text] regions n=1 fraction=0.0046 full=0 reason=crop age_ms=9 frame_gap=0
[screen-text] regions n=1 fraction=0.0046 full=0 reason=crop age_ms=76 frame_gap=0
```

The three whole-frame passes took 1626, 1626, and 1632 ms and posted 300 words. The seven crops took 152, 143, 143, 136, 136, 149, and 135 ms. Their word counts are 301, 304, 302, 302, 302, 303, and 302. Engine frames are 954, 1356, 1752, then 2095 through 2143. The two quiet stretches logged holds until `pixel_age_ms` 29658 and 29655. The third reached 24653, and the crops started. Ages on the ten passes are 6–149 ms. The frame gap is 0, 1, or 2. The file has no `field_not_paired`, `no_field_found`, `shape`, `unmeasured`, `stale_age`, or `stale_frame`.

Fraction 0.2006 is under the 0.40 cell share, so that whole frame is more than six rectangles or one rectangle covering at least 40% of the screen. Frame 953 is the heat line in this slice large enough to account for it.

### Side by side

The reason-reading row is 108.5 s, 34 passes, sum of pass `ms` 80025. The HP3.7 switch-on reading is 101.8 s and 23 of 23 `full=1`.

| | OCR median ms | OCR p95 ms | Passes per minute | full=1 | OCR ms per minute | sig25 median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Reason reading | 2288 | 2514 | 18.8 | 34/34 | 44253 | 0.0000 |
| HP3.7 switch on | 3366 | 3376 | 13.6 | 23/23 | 45856 | 0.0000 |
| HP6.5 | 143 | 1626 | 5.0 | 3/10 | 2932 | 0.0000 |

### Verdict

The published field stayed paired for the whole slice. Holds ran between the passes. The 30 s clock fired twice. The edits at the end cropped, each pass one rectangle. The opening `field_not_paired` read is outside this slice: frame 951 is already `baseline=0`. The first pass inside the slice is `reason=full` from the move at frame 953.

Tesseract time on this reading is 2932 ms per minute of the frame span. The reason-reading slice was 44253 ms per minute. Passes per minute went from 18.8 to 5.0. The median of 143 ms is the crop. The three whole-frame passes are 1626–1632 ms on a page that posted 300 words. The reason-reading page posted 381 and then 398.

Word recall against a full-frame pass on the same pixels was not counted. The 0.98 target is untouched. The switch stays off. This record does not make `PRESENCE_SCREEN_REGIONS` the default. Present p50 is 0.2 ms and p99 is 0.7 ms, beside the HP0.4 band of p50 0.3–0.5 ms and p99 0.7–1.1 ms.

## HP5.5 — detect beside the present loop

Not run.

Present p50 with `PRESENCE_VISION` off, and with the test double on. Detect milliseconds are for the double only. A named model's row is added when a later ticket names the weights.

## HP7.7 — a short move beside a new sentence

Not run.

P7 in `heat_shared_impl.md`. Two stretches on a release build of that commit, `PRESENCE_SCREEN_REGIONS=1`, `PRESENCE_PICTURES` unset. One move of about one row. One new sentence on an otherwise still page. The short move should log `reason=reordered` and keep the posted book until `due_30s` or a dirty cell the assignment cannot explain. The new sentence should still crop or read the whole frame. New `/tmp` names. The `heat-37*`, `heat-hp45*`, and `heat-65*` files stay. The session does not change the default.

## VB1 — book against the crop

Not run.

The counter landed in `ee97f34`. A book hit that reaches `verifyBox` logs `[locate] verify book=1 result=agree|next_line|missing|ocr_failed` on the locate process's stderr. `scripts/verify_book.py` prints `n`, `agree`, `next_line`, `missing`, and `ocr_failed`. The 30 s full read stays on the daemon log as `reason=due_30s`. That line names the clock and the new word count. It does not list which words changed. A second section is added if the count is repeated. Neither section turns the crop check off.
