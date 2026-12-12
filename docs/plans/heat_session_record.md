# Heat session record

The measured results of the heat tickets. Each section is appended after a session on this machine, from the script named in that section, with the date, the commit the daemon was built from, and how long each stretch ran.

No session has been run. The rows below are the slots.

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

Not run.

Taken on the P0 shader, before P4 adds the second buffer. P1 may already be in the build. P3 is off, so every pass is still the whole frame.

The reading stretch is the gate. Median `sig25` at or above 0.40 means P3 does not start. Present `p50_ms` and `p99_ms` from this section are the baseline later rows sit beside.

Script: `scripts/heat_baseline.py`.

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
