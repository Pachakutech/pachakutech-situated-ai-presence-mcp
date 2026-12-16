# Heat session record

The measured results of the heat tickets. Each section is appended after a session on this machine, from the script named in that section, with the date, the commit the daemon was built from, and how long each stretch ran.

HP0.4 has been run. The other sections have not.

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

Not run.

Same stretches as HP0.4, with `PRESENCE_SCREEN_REGIONS=1`, plus a control stretch with the switch off in the same run. The side-by-side block is OCR ms median and p95, passes per minute, fraction of passes with `full=1`, and median `sig25`. Word recall against a full-frame pass on the same pixels is written here when it has been counted.

This section decides whether the switch becomes the default. Until it exists, the targets (0.98 recall, 3× less Tesseract time on a quiet session) stay targets.

## HP4.5 — still pictures

Not run.

Reading, a still picture, and one video, with `PRESENCE_PICTURES=1`. Reading and video should show no line with `stable` greater than 0. The still picture should show at least one stable region. Present p50 is set beside the HP0.4 number. A video line with `stable` greater than 0 means P5 does not start.

## HP5.5 — crop beside the present loop

Not run.

Present p50 with `PRESENCE_PICTURE_ENCODER` off, and with the test double on. Encode milliseconds are for the double only. A named model's row is added when a later ticket names the model.

## VB1 — book against the crop

Not run.

Counts from `scripts/verify_book.py`: `n`, `agree`, `next_line`, `missing`, `ocr_failed`. A second section is added if the count is repeated after P3. Neither section turns the crop check off.
