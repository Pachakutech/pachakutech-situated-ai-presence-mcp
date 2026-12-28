# Mortal Eliot, 21 December 2026

The UI looked OK. This note is what the logs did around that. No code was changed.

Project `pj-72118a0b5f746533`, presence `p-5b0wyg`, driver log `/tmp/mortal-eliot/drive-pj-72118a0b5f746533.log`. Daemon pid 2190636, commit `2d8fbeb`, started with `PRESENCE_PICTURES=1` and the jenny_dioco voice. `PRESENCE_SCREEN_REGIONS` was unset. Eight loci, all `exact`, select and wait. The driver ran about 782 seconds and exited 0.

## The page opened on another workspace

`showCitations` returned `daemon rpc timed out (createProject)` at the usual five-second cap. The project was already on disk. The loci were selected without sending the citations again. `tour-start` made it active.

Chromium opened The Hollow Men on workspace 3. The active workspace was 2. The first task, `tk-1`, expired on "We are the hollow men" with match `pending`. The driver logged `task_not_active` before any glass line. The window was then moved to workspace 2 and the tour re-armed as `tk-2`. The glass read the opening line, union 151×11 at (1064, 747), and the bar was 161×21 at (1059, 742).

## Hands

From `events.jsonl` and the project register. Times are seconds after the first tour event.

| Line | Hand | Task |
| --- | --- | --- |
| We are the hollow men | accept | `tk-2` |
| With direct eyes, to death's other Kingdom | deny | `tk-3` |
| This is the dead land | deny | `tk-4` |
| Not with a bang but a whimper. | accept | `tk-5` |
| April is the cruellest month | accept | `tk-8` |
| I will show you fear in a handful of dust. | accept | `tk-9` |
| I had not thought death had undone so many. | deny | `tk-10` |
| Shantih shantih shantih | none | `tk-11` expired, match `notYetFound` |

"With direct eyes, to death's other Kingdom" has a deny and no `viewed` or `located` event. The driver log does have glass lines for it.

## The tour stepped back to the whimper

At +525 s the tour opened April as `tk-6`. That task has no `viewed`, `located`, or hand. At +663 s it wrote two tour rows for the whimper line as `tk-7`, also with no hand. Two seconds later it opened April again as `tk-8`, and that one was located and accepted. The driver log shows `tour: conceal` on the whimper locus, then `task_not_active`, then the April glass line.

`task_not_active` is in the driver log three times: before any glass line (`tk-1`), after a hollow-men find of 309×19 at viewport (129, 829), and between the whimper conceal and the April glass line.

## Glass text moved while the bar stayed

The settle lines kept the bar on the verse. The words in the glass line were not always the quote.

- "We are the hollow men" was also read as "We are the hollow fen/" (union 168×36) and later "W are the hollow men".
- "With direct eyes, to death's other Kingdom" was read as "‘With direct eyes, to deatf's other Kingdom" and then as the quote.
- "April is the cruellest month" was read as "April'is the cruellest month,".
- "I will show you fear in a handful of dust." was read as "T will show you fear in a handful of dust.".
- "I had not thought death had undone so many." was read as "T had not thought death had undone so many." After the Shantih find failed, one sample was "1 had not thought death had undone so rﬁ" through "Sighs, short and", union 324×52, and the next samples were the single line again.

"This is the dead land" and "Not with a bang but a whimper." matched the quote on every glass line in the log.

## Shantih

The browser find logged "did not see the phrase yet" eight times, then `tour: the find has not answered`. There is no glass line for "Shantih shantih shantih". The event file has `kind: located` for `lc-6cf3a30661463ef2` at +781 s. The task is `expired` and the match is `notYetFound`. The next driver line is `tour: the viewer window closed`, and the process exited.

## Pictures and speech

After this daemon's startup the log has 4401 `[pictures]` lines. Two have `regions=1` (`frame=6564 seeds=92` and `frame=6589 seeds=68`). Both are `stable=0`. The other 4399 are `regions=0`. None have `stable` greater than 0.

Speech played eleven sentences, all cache hits. The startup line `[speech] GLB has no viseme_* morph targets; driving the jaw only` is the known one.
