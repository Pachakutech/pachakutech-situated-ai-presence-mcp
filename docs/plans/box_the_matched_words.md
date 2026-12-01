# The bar is the words that matched

1 December 2026. Not started. One commit.

This replaces the remedy in [`same_row_two_columns.md`](same_row_two_columns.md). That file’s account of the 1 December run still stands. `splitColumns` is not the fix.

## Feasible

Tesseract’s TSV already gives each word its own rectangle. A level-5 row is `left`, `top`, `width`, `height`, then the confidence and the text. `parseTsv` in `src/locate/core.ts` keeps those four numbers on `Word`. The daemon’s `parse_tsv` forwards the same four columns, and `linesFromColumns` builds the same `Word`. The highlight’s top is the smallest `y` among the words handed to `unionBox`. Its bottom is the largest `y + h`. Its left and its right are the smallest `x` and the largest `x + w` of those same words. One formula, four edges.

The engine is not handing back a row rectangle for us to crop. Level 4 would be a text-line rectangle, and both parsers skip every level except 5. `block_num` and `line_num` are on the row and are discarded. The row we have been cropping is built afterwards: `groupLines` appends every word whose top is within `LINE_SLACK` (10) of the line’s first word, across the width of the viewer. The poem and “Alwyn’s Classic” became one row because their tops were within 10 pixels. Each of those words still had its own `x` and `w`.

The match already knows which words it scored. `matchPhrase` returns `Hit.start` and `Hit.end`, indexes into the token sequence. `pickRun` then keeps only the line index of the first token and the line index of the last:

```
return { start: seq[winners[0].start].line, end: seq[winners[0].end].line };
```

`cluster` unions `pageWords` of every word on those lines. On that run the wider side was the sidebar, so the bar was 163×12 at 1639,567 while the query was “This is the dead land”. The verse tokens were on the line. They never became the rectangle.

A second OCR pass is not required. The rectangles and the tokens arrive in the same reading. The bar is the union of the word rectangles the winning alignment already accepted.

Two edges of that rectangle are fixed by what Tesseract returns.

- A level-5 cell is one rectangle. The glued-cell fallback can read several query words out of one cell (`Welarelthelballow/men;`). The bar for that hit is the cell’s rectangle. The TSV does not cut a cell into per-letter boxes.
- Tesseract does not search for the quote. `findRun` does. “One go” means one reading: the alignment, then the rectangles of the words that alignment used. There is no API call that accepts the quote and returns the phrase box.

## Goal

A phrase the glass or the photograph has matched is boxed on the OCR words that matched. A second column that shares their baseline stays out of the rectangle. A passage still covers the lines between its anchors. A gap under 80 pixels stays one run of words, and a marginal line number still leaves the verse on the path that already drops it.

## What already stands

- `Word` is `{ x, y, w, h, text, conf }`. `parseTsv` reads level 5, columns left, top, width, height, conf, text.
- `groupLines` is the vertical join. `LINE_SLACK` is 10. `COLUMN_GAP` is 80. `LINE_PX` is 24. `BOX_PAD` is 0.
- `linesFromColumns` is the glass path. It groups and does not call `pageWords`. `prepareLines` is the photograph path. It groups, then replaces each line with `pageWords`.
- `pageWords` cuts once, at the widest gap of at least 80, and keeps the side whose glyphs sum to the greater width. Then `dropRightMargin` and `dropLeftPunct` drop a line number or a leading mark at a gap of at least 24. The test `a marginal line number and a leading mark leave the verse` is those drops.
- `sequence` tokenizes `lineText` of the whole line and stores only the line index. `cellsAligned` walks `tokens(word.text)` and gives up when that walk disagrees with `sequence`.
- `findRun` returns line indexes, or `"ambiguous"`, or `null`. `unionBox` unions `pageWords` of those lines, pads by the caller’s pad, and clamps to the window. A box under 8×8 is dropped.
- `placeGlass` logs `pageWords` of the first and last line. The quote in that line is the query.
- A passage query is `start ... end`. The run’s line indexes cover the opening line through the closing line, and the union is every word `pageWords` kept on those lines. `verseUnder` and `passageSpan` also return a line range, with no token span.
- The glued-cell plan boxed the line the cell sits on. For a line that is only that cell, the cell’s rectangle and the line’s rectangle are the same.

## Decisions that bind

1. **The token remembers its word.** `sequence` walks each word, then `tokens(word.text)`, in the word’s left-to-right order. Each entry keeps the line index and the index of that word on the line. A cell that normalizes to several tokens shares one word index. This is the walk `cellsAligned` already requires. `Hit.start` and `Hit.end` stay indexes into that sequence.

2. **The run keeps the token span.** `Run` gains `from` and `to`, the winning hit’s token indexes, beside the line indexes `start` and `end`. `pickRun` sets all four. `verseUnder` and `passageSpan` keep returning a line range with `from` and `to` unset. A passage that `findRun` itself matched sets `from` on the opening token and `to` on the closing token, so the words between the anchors are inside the span.

3. **The bar is those words.** `wordsOfRun` collects every word that owns a token in `[from, to]`. On one line, a gap of at least `COLUMN_GAP` between neighbors in that set splits the set into pieces. A piece stays when it contains a token the alignment accepted, or when it is the only piece on that line. A middle line of a passage has no accepted token; its piece stays when that piece’s horizontal span meets a kept piece on the previous line of the run. A sidebar past an 80-pixel gap fails both tests. A justified space under 80 stays in the piece, so a longer middle line of a stanza stays whole. `unionBox` uses `wordsOfRun` when `from` and `to` are present, and the same min-`x`, min-`y`, max-`x+w`, max-`y+h`, pad, and window clamp it uses now. A run with no token span, which is `verseUnder` and `passageSpan`, still unions `pageWords` of its lines.

4. **The photograph sees both columns before it matches.** `prepareLines` groups, then applies `dropRightMargin` and `dropLeftPunct`, and does not take the wider side. The wider-side cut stays inside `pageWords` for the span-less union and for the margin test. A short verse beside a wider sidebar is still on the line `findRun` reads, and decision 3 boxes the verse.

5. **The declare names the words in the bar.** `matchedText`, `meanConfidence`, and the two line strings in `placeGlass` use `wordsOfRun` when the run has a token span. The glass line for “This is the dead land” quotes that verse. The rectangle’s `x` is the verse.

6. **The daemon stays.** No change under `daemon/src`. No stage, no restart. Level 5 is already the word box.

## Acceptance

Node tests from the checkout. No Cargo.

| ID | Test | What it holds |
|---|---|---|
| BW1 | The glass bar is the verse beside a wider sidebar | Five words, “This is the dead land”, and a sidebar whose glyph width is greater. Tops equal. The gap is 90. `linesFromColumns` and `glassMarks` return one mark. Its box is the union of the five verse words: `x` at the verse, width the verse, top and height the verse. The sidebar’s `x` is outside the box. The declare line, captured from stderr, contains `This is the dead land` and does not contain the sidebar’s first word. |
| BW2 | A gap of 79 stays in the phrase | The same five words with a 79-pixel gap before the last word. One mark. The box runs from the first word’s left through the last word’s right. |
| BW3 | A passage keeps the stanza and loses the side column | `hooded hordes ... falling towers` across three lines, the middle line longer than the anchors, and a sidebar on the opening line past a gap of 90. The box contains the middle line’s rightmost word and both anchors. The sidebar’s `x` is outside the box. `the fellow-mortal passage holds man's dominion and stops before doubtna` passes unchanged. |
| BW4 | The cell and the margin stay | `one glued cell matches the verse` still boxes 220×16 at 40,640. `a marginal line number and a leading mark leave the verse` passes unchanged. The `findRun` assertions that deep-equal `{ start, end }` also expect `from` and `to`. |

## Commit

`locate: the bar is the words that matched`

- `src/locate/core.ts` — the token’s word index, `from` and `to` on the run, `wordsOfRun`, `unionBox` and the declare. `prepareLines` stops taking the wider side.
- `test/glass.test.ts` — BW1, BW2
- `test/locate.test.ts` — BW3, BW4
- `test/gluedCell.test.ts` — the `{ start, end }` deep-equals gain `from` and `to`

`tsc` is run so the checkout’s `dist/locate` matches `src/locate`. Those `dist` files are gitignored. The daemon is not built.

## Out of scope

- `settleRule`, `LINE_SLACK`, `COLUMN_GAP`, `LINE_PX`, `PHRASE_SKIP`, and `tokenCost`. The numbers stay. The 80 in decision 3 is the column gap that is already there.
- `splitColumns`, and any second vote that picks a column after a bad union. The match’s own words are the bar.
- Using `block_num` or `line_num`, or a level-4 line rectangle, as the column. The word rectangle is already on the level-5 row.
- Cutting a glued cell into per-letter boxes. A second Tesseract pass. `--psm`. Screen text.
- `verseUnder` and `passageSpan`. They have no token span, and they keep the `pageWords` union they have now.
- The browser find’s band, the tour’s candidate list, and running the mortal Eliot demo.

## Read with

- `src/locate/core.ts` — `parseTsv`, `groupLines`, `pageWords`, `sequence`, `pickRun`, `unionBox`, `placeGlass`, `prepareLines`
- `daemon/src/screen_text.rs` — `parse_tsv`
- [`same_row_two_columns.md`](same_row_two_columns.md) — the run this box would have painted as the verse
- [`complete/centered_passage_unmarked.md`](complete/centered_passage_unmarked.md) — why 80 stays, and why a line number drops at 24
- [`complete/words_inside_the_token.md`](complete/words_inside_the_token.md) — the glued cell, whose bar is that cell
