# Heat session record

The measured results of the heat tickets. Each section is appended after a session on this machine, from the script named in that section, with the date, the commit the daemon was built from, and how long each stretch ran.

HP0.4, HP3.7, and HP4.5 have been run. The other sections have not.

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

## HP5.5 — crop beside the present loop

Not run.

Present p50 with `PRESENCE_PICTURE_ENCODER` off, and with the test double on. Encode milliseconds are for the double only. A named model's row is added when a later ticket names the model.

## VB1 — book against the crop

Not run.

Counts from `scripts/verify_book.py`: `n`, `agree`, `next_line`, `missing`, `ocr_failed`. A second section is added if the count is repeated after P3. Neither section turns the crop check off.
