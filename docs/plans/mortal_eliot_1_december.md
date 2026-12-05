# Mortal Eliot, 1 December 2026

Post-mortem of `pj-20244f44e36a35ee`, run `run-40236efb1c8d3a46`. Select, wait. Presence `p-1hgv6d`. The driver was killed after it had been up; it was left killed. The project was left where it is. Nothing here was implemented.

The opening pair came up on their own words, both bars at once, at scroll 0. Hands, the note field, and the narration all worked on the locus the tour was waiting on. “This is the dead land” was the verse this time, 137×11 at 1083,574. The misses are the hover row on every other bar, the arrows, April after its accept, and the last citation.

## The run

Eight sources, one locus each, `tk-4` through `tk-11` as `sr-1` through `sr-8`. The cursor walked that order and never stepped back.

| Locus | Spoken | Hand | What the bar did |
| --- | --- | --- | --- |
| We are the hollow men | yes | accept | 162×21 at 1078,706, with the next line also up |
| With direct eyes, to death's other Kingdom | no speech line | deny | Painted at 1077,1041 while hollow men was the task. Taken down before dead land. No `shown`, no `located` |
| This is the dead land | yes | accept | 147×21 at 1078,569. Glass text is the verse |
| Not with a bang but a whimper. | yes | deny | 220×42 at 1075,558. Glass read “Not with bang but a whimper.” |
| April is the cruellest month | yes | note `w` then `wrods`, then accept | 201×28 at 1067,685, then down. Not declared again |
| I will show you fear in a handful of dust. | yes | accept, about 100s after it was shown | 306×30, following the page. Last paint 1048,70, then down |
| I had not thought death had undone so many. | yes | deny | 364×66, and once 376×105. Glass often opens on “many,” |
| Shantih shantih shantih | no speech line | none | No highlight line. The ledger’s last row is `located` |

Driver log: the tour-drive terminal of this session, ending `tour: the find has not answered`. Daemon log: `/run/user/1000/pachakutech/presence-daemon.log` from the hollow-men highlight at line 8531 through the dust bar taken down at line 9390. Ledger: `events.jsonl` in the project directory, 43 rows. The video player was not opened.

## What “active” is

Active is the current item of the one live task: `task.items[task.index]` in `daemon/src/task.rs`. `runTour` in `src/locate/tour.ts` locates that phrase, highlights it, speaks its narration, sends `narrationDone`, and then holds until the daemon leaves that index.

On this pace, wait, `consider` advances when that phrase has an accept or a deny, or when the item’s clock expires. The clock is only for an item whose narration is empty. Every citation in this tour has a narration, so a hand is the way the index moves. `narration_done` is set by that signal and cleared when the item advances (`mark_narration`, around line 1468). Wait does not read it. The flag lives on the task, for the item the index is on.

The hover row is drawn for any mark the pointer enters. Check and X go through `write_row_hand` (around line 751). That function returns immediately unless `hand_reachable` is true: the phrase is an item of a live task. `arm_leave` then arms the page change only when the phrase is the current index. A color stored on some other item of the same task would stay on that item, and the index would stay put.

This run never had that second case. Each task holds one locus. A second bar on the same page is another source’s locus, painted because it shares the open document. It is not an item of the live task, so check and X return before a row is written. Scrolling a bar into view does not change the index.

Direct eyes is the sample. Its bar was up beside hollow men, at 279×14 and y 1047, while `tk-4` was the task. The ledger has no hand on it from that interval. Speech for hollow men played. Direct eyes has no speech line at all. About 20s after `tk-5` opened, a deny was stored on direct eyes, with no `shown` and no `located` in between. The bar that was already painted accepted the hand once that phrase was the task’s item. The driver then printed `task_not_active`, which is the daemon’s reply when a resolve or a tour signal arrives for a task that is no longer live, and moved on to dead land.

The pad’s open does not call `hand_reachable`. The only note in the run is the one typed on April while April was the task. The run does not show what the pad does on a companion.

## Direction from this sitting

Recorded here so the next cut can start from it. Not started. No commit.

The index is the piece that can go. What a locus needs instead is an ephemeral flag: this narration has been spoken once. Setting the flag does not check that the audio came out in any particular way. `narration_done` is the nearest signal the code already has, and it does not do this job. It is cleared on the advance, it sits on the task, and wait ignores it.

A yellow, green, or red change on any highlight resumes the tour at the next locus whose narration has not been spoken. If any such loci remain when the end is reached, the tour starts from the top and takes them. That pass is the untoured state. Narration may play over a locus that already has a color. Masking that can wait.

The resume control is a play button of the same kind as a stereo’s, the same size and shape as the forward arrow: a circle, `BUBBLE_PX` 44. It sits just above that arrow, in the lower right of the output. Pausing the narration waits. For now the button resumes the tour at the first unspoken narration in the whole tour, across documents. It is visible while a knowledge-base tour is running, and a bit more transparent when no phrases are expected on screen.

Those are two starts. A color change continues at the next unspoken locus, wrapping to the top if the end still has some. The play button starts at the first unspoken locus in the tour.

## The arrows

The bubbles are not tied to a locus being on screen. `show` in `daemon/src/document_arrows.rs` draws the back bubble when the scroll is at the top and a previous source row exists, and the forward bubble when the scroll is at the bottom and a next source row exists. The end is the document’s scroll, within `SCROLL_SLOP` of 2 pixels. A locus sitting at the window’s edge is not an end. A failed or missing read hides the bubble that needed the number.

Both bubbles are of the whole output. Back is inset by its own diameter, at (44, 44). Forward is the opposite corner, at `(screen_w − 88, screen_h − 88)`. Resting alpha is `EDGE_ALPHA` 0.28. A click is `PrevSource` or `NextSource`. It writes no hand. The first source has no back. There is no separate control for the previous locus.

Hollow Men opened at scroll 0 with both lines on screen, hollow men at y 711 and direct eyes at y 1047. `sr-1` has no previous row, and scroll 0 is not the bottom: the whimper line was found later at scroll 3284. Both bubbles stay hidden in that reading, which is what the rule says when the top locus and another locus share the window.

The same rule hides both bubbles through the middle of a page. Dead land was at scroll 1428, dust at 950, and the undone chase moved through 970, 1623, 2070, and 2260. A locus near the top or the bottom of the window during any of those readings does not turn a bubble on. Whimper at scroll 3284 may or may not have been the bottom. The driver log records the scroll offset beside the glass line, and it does not record `scrollHeight`, so that one edge is not in the log.

Waste Land’s first paint was April at scroll 0. The previous source row is whimper, on the other site, so a back bubble was eligible if the driver had reported that top. The daemon does not log the edge report or the bubble. The log therefore does not say whether the circle was painted. If it was, it was 44 pixels at the screen’s upper left, alpha 0.28, while the verse sat near x 1070. No arrow click is in the ledger. The only control that steps to the previous website is that bubble, and this run never took it.

## April, the find, and the bar at the top

April was highlighted on the first arrival. The glass line is 189×16 at 1073,691, scroll 0, and the line text is the quote. The daemon bar is 201×28 at 1067,685. The speech is “Spring is cruel because it stirs what winter kept dead.” The accept is in the ledger, and the next daemon line for that phrase is `lc-9ef66c04a919265d down`. After that down, neither log declares April again. The later stretch with no April highlight matches the log. The first arrival had the bar and the speech.

Immediately before that glass line the driver logged `locate: viewer find high 219x22 at 103,576`. That is the driver’s own find band, above the verse. Neither log names a popup, a window title, or a second viewer. Once April’s bar is down, a click on those words reaches the page. A find UI the page then opened is outside these logs.

The bar that finishes at the top of the output is dust, `lc-84ab208dd2ade2e7`, 306×30 at 1048,70, and the next line takes it down. April’s rectangle was 201×28. The player was not opened. A mark that remained on the words “April is the cruellest month” after the accept is not a highlight this daemon logged.

The eight `locate: browser find did not see the phrase yet` lines sit with `tour: the find has not answered`, after the undone deny. That hop is Shantih.

## Shantih

`tk-11` opened on `lc-cf2dc784a843c4b6`. The ledger has the tour row and, about 39s later, a `located` row. It has no `shown`, no `dwelled`, and no hand. The daemon log has no highlight and no speech for that phrase, and the driver log has no glass line for it and no occurrence of the word. The driver’s last locate for the hop is the unanswered find, and the glass that follows is undone and dust.

`reportMiss` writes `located` when it already believes a mark is up, and `notYetFound` otherwise. `paint` inserts the phrase into its box map before the highlight call, so a call that fails after that insert still looks, to the miss path, like a mark. The success path highlights and then resolves. A highlight the daemon accepted is a `[highlight]` line, and there is none. There is also no `notYetFound` row. The `located` row and the missing bar disagree, and the logs do not say which call wrote the row.

## The undone bar

Through the Waste Land scrolling, the undone declare often starts at “many,” and the union is 42 pixels tall, and in the daemon 105. That is the matched lines boxed together, which is the miss already written in `box_the_matched_words.md`. That ticket was not in this binary. Dead land landing on the verse in this run is one sample of the old crop. The whimper line also dropped the article and still placed a bar.

## Left as it was

The driver stayed killed. `pj-20244f44e36a35ee` was not resumed and not restarted. The daemon and `p-1hgv6d` were left up. No source edit, no stage, no commit. The play button, the spoken-once flag, and the untoured wrap are the direction above, and they are not started.
