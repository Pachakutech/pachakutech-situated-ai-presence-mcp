# Same row, two columns

1 December 2026. The problem statement stands. The remedy under “Decisions that bind” is superseded by [`box_the_matched_words.md`](box_the_matched_words.md). Do not implement `splitColumns`.

## The problem

On the mortal Eliot run of 1 December 2026 the glass painted “Alwyn’s Classic” for the locus “This is the dead land”, then a later sample moved the bar onto the verse. The driver log is the declare

```
[glass] lc-4cf1d0ee1454cc85 "This is the dead land" lines "Awyn's s Classic Classic - Barddybach -garca" .. "Awyn's s Classic Classic - Barddybach -garca" union 163x12 at 1639,567
```

and, on the next readings that actually contained the verse,

```
[glass] lc-4cf1d0ee1454cc85 "This is the dead land" lines "This is the dead land" .. "This is the dead land" union 137x11 at 1083,574
[glass] settle column shown 163x12 at 1639,567 measured 137x11 at 1083,574 scroll 1428
[glass] settle narrow shown 163x12 at 1639,567 measured 137x11 at 1083,574 scroll 1428
```

The verse and the sidebar sat on one row. The sidebar is to the right of the verse. The wrong bar and the right bar share a height: y 567, then y 574.

Those two distances are different axes.

`groupLines` in `src/locate/core.ts` joins words whose tops are within `LINE_SLACK`, which is 10 pixels. That slack is vertical. A word at the same baseline as the verse joins the verse’s line however far to the right it sits. The poem and “Alwyn’s Classic” were one line because their tops were within 10 pixels.

`pageWords` then walks that line from left to right and measures the empty horizontal gap between each pair of neighbors. `COLUMN_GAP` is 80 pixels. When the largest of those gaps is at least 80, the line is two columns, and `pageWords` keeps the column whose glyphs sum to the greater width. The gap between the verse and the sidebar was that horizontal gap. It can be hundreds of pixels while the tops stay inside the 10-pixel vertical slack. Both numbers were true on this row.

The match and the box do not use the same words.

`findRun` reads `lineText` of every word on the line. The verse tokens are in that string, the alignment cost is exact, and the run is the line index. `placeGlass` then logs `pageWords` of that line, and `unionBox` builds the rectangle from `pageWords` as well. On this row the sidebar’s ink was wider than the verse, 163 pixels against the 137 the verse measured on the later sample, so the kept side was `Awyn's s Classic Classic - Barddybach -garca` at x 1639. The quote in the log is the query. The line text in the log is the side `pageWords` kept. The sidebar tokens alone cannot satisfy `tokenCost` for “this is the dead land”. The verse was on the line, and the column vote threw it out of the box.

`pageWords` was built for a margin beside a wide verse. [`complete/centered_passage_unmarked.md`](complete/centered_passage_unmarked.md) keeps `COLUMN_GAP` at 80 so a justified word space stays one line, and it drops a line number by a separate 24-pixel rule. The width vote assumes the text you want is the wider side. A short verse beside a wider sidebar loses that vote.

The settle delay is a consequence. The first correct measurement was the same height and a narrower width, so `settleRule` named it `column` and kept the sidebar bar. The following sample repeated that width, `settleRule` named it `narrow`, and the bar moved to x 1083. The browser find on the same beat reported the phrase at viewport x 136 and called the band high. That rectangle is the locator. It is not the yellow bar.

## Goal

A phrase whose words share a baseline with another column is boxed on the words that matched. The other column stays its own line. A gap under 80 pixels stays one line, and a marginal line number still leaves the verse.

## What already stands

- `LINE_SLACK` is 10. `COLUMN_GAP` is 80. `LINE_PX` is 24. `BOX_PAD` is 0.
- `groupLines` sorts by y, then by x, and appends a word to the current line when its top is within the slack of that line’s first word.
- `linesFromColumns` is the glass path. It calls `groupLines` and does not call `pageWords`. `prepareLines` is the photograph path. It groups, then replaces each line with `pageWords`.
- `findRun` tokenizes `lineText` of each line as stored. `pickRun` returns line indexes.
- `unionBox` unions `pageWords` of each line in the run. `placeGlass` logs that same `pageWords` text.
- `dropRightMargin` drops a right-edge line number, and a single capital in that cluster, when the gap before it is at least `LINE_PX`. `dropLeftPunct` drops a leading punctuation mark with that same gap. The test `a marginal line number and a leading mark leave the verse` is those two drops. A number sitting 8 pixels from the verse stays, because 8 is under 24 and under 80.
- `settleRule` is unchanged by this ticket. Once the first box is the verse, the column-then-narrow delay does not arise.

## Decisions that bind

1. **A horizontal gap of `COLUMN_GAP` splits the line, and both sides stay.** `splitColumns` lives in `src/locate/core.ts`. It walks one line in x order and starts a new line at every gap of at least 80 pixels. A line with two such gaps becomes three lines. The pieces stay in left-to-right order. `groupLines` itself stays the vertical join.

2. **Both line builders emit the pieces.** `linesFromColumns` groups, then splits. `prepareLines` groups, splits, then runs `pageWords` on each piece. The glass match and the photograph match both see one column as one line.

3. **`pageWords` no longer votes.** The block that keeps the wider side of an 80-pixel gap comes out. `dropRightMargin` and `dropLeftPunct` stay, and they still run after the words are one column. A justified space under 80 pixels is still one line. A line number 30 pixels past the verse still drops. A line number 8 pixels past the verse still stays.

4. **The box is that column.** `findRun` matches inside one piece. `unionBox` of that run has no second column to include. The glass declare’s line text is the words inside the box, so a hit on “This is the dead land” logs that verse and a rectangle whose x is the verse.

5. **The daemon stays.** No change under `daemon/src`. No stage, no restart.

## Acceptance

Node tests from the checkout. No Cargo.

| ID | Test | What it holds |
|---|---|---|
| SC1 | `splitColumns` keeps both sides of an 80-pixel gap | A verse of five short words and a sidebar whose glyph width is greater, tops equal, gap 90. The result is two lines. The left line’s text is the verse. The right line’s text is the sidebar. A gap of 79 stays one line. Two gaps of 90 produce three lines, left to right. |
| SC2 | The glass bar is the verse | Those two columns go through `linesFromColumns` and `glassMarks` with the query “This is the dead land”. One mark. Its box is the verse’s union, x at the verse, width the verse. The sidebar’s x is outside the box. The declare line, captured from stderr, contains `This is the dead land` and does not contain the sidebar’s first word. |
| SC3 | The margin tests stay | `a marginal line number and a leading mark leave the verse` passes unchanged: 30-pixel gap drops `420` and `R`, an 8-pixel gap keeps `420`, a leading `;` with a gap of at least 24 drops. |
| SC4 | A wide verse still beats nothing | A verse wider than a trailing line number, gap 90, split into two lines. `pageWords` on the verse line keeps the verse. `pageWords` on the number line is the number alone, and `dropRightMargin` has no verse beside it on that piece, so the number line remains a line of its own and `findRun` for the verse does not include it. The verse box’s right edge is the verse. |

## Commit

`locate: a match boxes its own column`

- `src/locate/core.ts` — `splitColumns`. `linesFromColumns` and `prepareLines` call it. The wider-side vote leaves `pageWords`.
- `test/locate.test.ts` — SC1, SC3, SC4
- `test/glass.test.ts` — SC2

`tsc` is run so the checkout’s `dist/locate` matches `src/locate`. Those `dist` files are gitignored. The daemon is not built.

## Out of scope

- `settleRule`, `LINE_SLACK`, `COLUMN_GAP`, `LINE_PX`, and `PHRASE_SKIP`. The numbers stay. The split uses the 80 that is already the column gap.
- A second vote that prefers the column containing the query after a bad union. The match never sees the two columns as one line.
- The browser find’s `high` band, the tour’s candidate list, and screen text. This is the line the glass and the photograph hand to `findRun`.
- Running the mortal Eliot demo in this commit.

## Read with

- `src/locate/core.ts` — `groupLines`, `pageWords`, `linesFromColumns`, `unionBox`, `placeGlass`
- `docs/plans/complete/centered_passage_unmarked.md`, the 80-pixel cut and the 24-pixel margin
- The driver log of project `pj-2981137bd96b1821`, the `lc-4cf1d0ee1454cc85` declares
