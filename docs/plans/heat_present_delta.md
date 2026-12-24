# Present time before and after the picture terms

The chart is the paired present lines from `heat_session_record.md`. HP0.4 is 15 December, daemon `6850d81`, before the terms buffer. HP4.5 is 21 December, daemon `2d8fbeb`, with that buffer in the same dispatch. Both sessions left `PRESENCE_SCREEN_REGIONS` unset. The number is the median of the once-a-second `[present]` line.

![Present p50 and p99](heat_present_delta.svg)

| Stretch | HP0.4 p50 | HP4.5 p50 | Delta | HP0.4 p99 | HP4.5 p99 | Delta |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Reading | 0.3 | 0.3 | 0.0 | 0.7 | 0.7 | 0.0 |
| Video | 0.5 | 0.3 | −0.2 | 1.1 | 0.7 | −0.4 |

Reading matches. Video is lower on the later day. The two video stretches are different clips, so that drop is not a measured saving from the extra store. On a 1920×1080 grid the terms buffer is 20,736 bytes beside the heat cells. Present time on the reading pair did not move.

HP0.4 also recorded coding 0.4 / 0.9, browsing 0.4 / 0.9, and scroll 0.4 / 1.0. HP4.5 has no pair for those. Its still-picture stretch was 0.3 / 0.7 and has no before column.

OCR milliseconds are not on this chart. HP0.4 reading was 3942 ms and HP4.5 reading was 1318 ms, on different pages, with the regional switch off both times. The comparison that would put OCR on and off side by side is HP3.7. It has not been run.
