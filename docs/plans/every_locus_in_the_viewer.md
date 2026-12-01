# Every locus in the viewer

1 December 2026. Not started. One commit. The finished epic this corrects is [`complete/tour_page_marks.md`](complete/tour_page_marks.md), landed by `91243d66` (`91243d66bdcb8a42f7cb9aea46f1fe5745e76820`, 21 November 2026, "highlights all loci in a tour as they appear on page (with user decision)").

The ask is that every locus visible in the media viewer is highlighted, in the hand already stored. The media is the webpage, PDF, or other document the viewer has open. Narration and the point stay on one locus. That part of the epic stands.

## Why the opening shows one bar

In the project store a source is one row. The row has an address. On the citation walk it also has one quote.

`showCitations` builds one row per citation (`src/projectTools.ts`). `source_records` numbers them `sr-1` onward and keeps a repeated URL as a repeated row (`daemon/src/project.rs`). `cite_source` stores one locus on that row (`daemon/src/select.rs`).

The Hollow Men page is one address. The demo's project holds four rows that all name it:

| Row | Sentence on that row |
|---|---|
| sr-1 | We are the hollow men |
| sr-2 | With direct eyes, to death's other Kingdom |
| sr-3 | This is the dead land |
| sr-4 | Not with a bang but a whimper |

On this walk a row and a locus are the same thing counted twice. A shortlist row is one URL or one file and can hold several loci, up to five passages. The word in the original ask was the media in the viewer. The word the painter received is the row.

`91243d66` did the paint work. The same commit also moves finished plans into `docs/plans/complete/`. The painter is these edits:

- `src/locate/core.ts`. `MARK_CAP` goes. `glassMarks` places the current locus, then every other candidate the reading finds. A miss is absent. `onPage` keeps a PDF locus whose stored page is the viewer's page. For the web it returns the list it was given.
- `src/locate/driveTourLive.ts`. The list is read from `queryProject`, then `sourced` keeps loci whose `sourceId` is the open row. `concealLeft` and the watch drop a held bar that is outside that list. The current index is declared with `aim: true`. Companions omit `aim`.
- `daemon/src/highlight.rs`. `MAX_MARKS` goes. `visible` returns every held mark. `aim_heat_rects` stamps the aim rectangle.
- `daemon/src/overlay.rs`. `sync_marks` builds one surface per locus.
- `daemon/src/registry.rs`. An aim past the old three is still the point.
- `daemon/src/task.rs`. After accept, the index moves and the answered locus stays green. `hand_reachable` and `phrase_of_mark` write a hand only for a phrase that is an item of the live task. `a_locus_outside_the_twelve_takes_no_hand_and_a_companion_does` is that rule.

The tests that landed with the epic put several loci on one glass and check that all of them paint. Those loci are already the candidate list. While `sr-1` is open, that list is "We are the hollow men." The next line is on the page and it is `sr-2`, so the reading is never asked for it. `docs/start_the_tour.md` records the result in "What comes back on the glass": a quoted citation is one source and one locus, and the glass paints the loci of the source that is open.

One sentence of the epic was left unbuilt on purpose. A tap on a locus outside the task's items does not write a hand. A hand stored before the task reaches that locus makes the leave treat the item as already answered.

## Goal

While a document is the one in the viewer, every locus of that document that the reading finds is painted. Stepping the tour to another row of the same address leaves those bars up and does not load the document again. A different address is a different document: the viewer opens it, and the bars of the address just left come down.

## What already stands

Do not rebuild any of this.

- Hands are skip, accept, and deny. Colors are yellow, green, and red. A locus the register has not entered is skip. `lociFromProject` reads that from `register`.
- `glassMarks` searches the lines it is given. A candidate the reading does not find is absent. `keepHeld` keeps a placed box when a later reading misses it. `followScroll` drops a box that enters `EDGE_BAND` (0.05).
- `onPage` is the PDF page cut. A null page does not match a numbered open page. The web arm returns its input unchanged.
- The current index is the only aim. Companions omit `aim`. Heat is the aim rectangle. `visible_interest` stays that one box.
- Narration is the current task item. `seed_for` still takes at most twelve loci of the open row. `runTour` is unchanged.
- A tap writes a hand only when the phrase is an item of the live task. A companion inside that task moves the index (`is_reentry`). A phrase outside it takes no hand.
- The arrows step one row, at the ends of the scroll. The first row has no back bubble. The last has no forward bubble. `PrevSource` and `NextSource` stay.
- `queryProject` returns `project.sources[]` with `sourceId` and `reference` (`Source` is camelCase), and `loci[]` with `locusId`, `sourceId`, `words`, and `page`. Locus rows omit `pseq`. The driver already walks loci in pages of 500.
- `openWeb` navigates when the locate port is already up (`a web open publishes the locate port, and a pdf open does not` expects `["port", "nav"]`). The first open of an address still does that. `openPdf` spawns Evince. `driveOnce` still reports the open and runs the new task after `launch`.
- A new `performance.timeOrigin` is a new document. `dropAll` runs on that change. The locate browser's `Page.navigate` is what changes it, including a navigate to the URL already showing.

## Decisions that bind

1. **The document is the open row's address, compared as the stored string.** `lociOnDocument(loci, sources, openSourceId)` lives in `src/locate/core.ts`. `sources` are `{ sourceId, reference }`. The open row is the source whose `sourceId` equals `openSourceId`. The result is every locus whose `sourceId` names a source with that same `reference`. Kind is not consulted. A trailing slash, a scheme, and a fragment are part of the string. There is no canonicalizer and no join on `doc_key`. Two fetches of one page can disagree in bytes, and the viewer is showing the address it was given.

2. **`sourced` asks for the document.** It still reads `queryProject`. It takes `project.sources` from the first page of that walk and keeps that list when later pages add loci. It passes the merged loci, that source list, and the open row to `lociOnDocument`, then the existing `onPage` cut. A missing `project.sources` keeps today's row filter, so a reply that has loci and no source list still paints the open row. An empty document list falls back to the task items, as `sourced` does today when the project list is empty.

3. **The rest of the painter is the list it is handed.** `glassMarks`, colors, `aim: true` on the current index only, conceal of a locus that is not a candidate, the edge band, and `dropAll` on a new generation stay. A locus of the same address on another row is a candidate, so `concealLeft` and the watch leave its bar in place. A locus of another address is not a candidate, so those two drop it.

4. **The same address does not load again.** The driver remembers the reference it last opened, separately from the `reference` field `queryProject` overwrites with the new request. `sameShowing(shown, next)` in `src/locate/openSource.ts` is true when both sides are web and the URLs are equal, or both are pdf and the paths are equal. `launch` in `driveTourLive.ts` returns without calling `navigate` or `openPdf` when `sameShowing` is true. It leaves `viewerAddress` as it was. A different address, and the first open, use today's `launchListed`. `driveOnce` still reports the source open and still runs the new task, so the narration moves to the new row while the page stays.

5. **The hand rule stays the task's items.** This commit does not edit `daemon/src/task.rs`. A bar whose phrase is not in the live task takes no hand and does not move the index. The arrow is how the tour reaches the next row. When that row's task is live, its locus is an item and the existing tap path applies.

6. **The daemon binary stays.** No change under `daemon/src`. No stage, no restart. The three-mark cap is already gone.

7. **One paragraph of `docs/start_the_tour.md`.** Under "What comes back on the glass", the sentences that say a quoted citation is one source and one locus, and that the glass paints the loci of the source that is open, become: the glass paints every locus of the document in the viewer that the reading finds. A document is the address of the open row. A quoted citation is still stored as one row and one locus, and several rows may name one address. The arrow sentences stay: the arrows step one row, the first has no back arrow, the last has no forward arrow.

## Acceptance

Node tests from the checkout. No Cargo. The live check is not part of the commit gate.

| ID | Test | What it holds |
|---|---|---|
| EL1 | `lociOnDocument` keeps every row of the open address | Four loci. `sr-1` and `sr-2` share `https://allpoetry.com/The-Hollow-Men`. `sr-5` is the Waste Land URL. Open row `sr-1`. The result is the three Hollow Men loci, including a row that is not `sr-1`. The Waste Land locus is absent. Open row `sr-5` returns only that locus. |
| EL2 | `onPage` still cuts a PDF after the document join | Two rows, one file path, pages 1 and 2. A third row is another path, page 1. A fourth locus has `page: null`. Open the file on page 1. `lociOnDocument` then `onPage` returns the page-1 locus of that file. The other path, the other page, and the null page are absent. The web arm of `onPage` still returns every locus it was given. The existing test `onPage keeps the pdf page that is open and every locus of a web source` stays. |
| EL3 | A one-row document still paints every found locus | Five loci, one `sourceId`, one reference. `glassMarks` returns each one the lines contain and omits the one they do not. This is the epic's glass, and `two skips and one accept stay, and a quote that is absent does not` stays green, red, and yellow as written. |
| EL4 | The Hollow Men opening | Lines contain "We are the hollow men" and "With direct eyes, to death's other Kingdom". They omit "This is the dead land". Candidates are EL1's Hollow Men list, current is `sr-1`'s locus, and the register has not entered the others. `glassMarks` returns the two lines it can see, both yellow, current first. The dead-land locus is absent. |
| EL5 | A stored hand on another row keeps its color | The same lines. The register has accepted `sr-2`'s locus. That bar is green. `sr-1` is current and yellow. `current: true` is only `sr-1`. |
| EL6 | `sameShowing` is the address and the kind | Web URL equal to the one showing is true. The same characters as a PDF path is false. A different URL is false. Two PDF paths equal is true. A different path is false. `null` showing is false. |
| EL7 | A second open of the same URL does not navigate | Port already up, `sameShowing` true. `launchListed` is not called. The noted order has no `nav`. The existing `a web open publishes the locate port, and a pdf open does not` stays `["port", "nav"]` for an open that does not pass a showing address. `a parked url on an open port is navigated and the tour runs after ok` stays: the first open still navigates, reports, and runs the task. |
| EL8 | A same-address step still runs the new task and keeps the latch | A driver launch whose showing reference equals the new request returns reused, does not clear the viewer address, and the following `driveOnce` still reports `ok` and runs the new `taskId`. A request whose reference differs clears the latch and calls `launchListed`. |
| EL9 | Live check, when a demo is asked | Mortal Eliot, `sr-1` open, both opening lines in the viewport. Two yellow bars. The point is on "We are the hollow men." "This is the dead land" and the whimper line stay unpainted until the reading contains them. The arrow to `sr-2` leaves the first bar up, moves the point to the second line, and does not load the poem again. The arrow that reaches The Waste Land loads that page, and the Hollow Men bars come down. |

EL1 through EL8 are the commit. EL9 waits for a demo.

## Commit

`tour: paint every locus of the document in the viewer`

- `src/locate/core.ts` — `lociOnDocument`
- `src/locate/openSource.ts` — `sameShowing`. `openWeb` and `openPdf` stay. The skip is the driver's `launch`, which does not call them.
- `src/locate/driveTourLive.ts` — `sourced` uses the document list. `launch` remembers the showing reference and skips a same-address open. `viewerAddress` stays on that skip.
- `test/glass.test.ts` — EL1 through EL5
- `test/openSource.test.ts` — EL6
- `test/driveTour.test.ts` — EL7 and EL8, against the live launch or a helper it calls. The harness tests that expect a first-open navigate stay.
- `docs/start_the_tour.md` — the one paragraph in decision 7

`tsc` is run so the checkout's `dist/locate` matches `src/locate`. Those `dist` files are gitignored. The daemon is not built and not staged.

## Out of scope

- Folding repeated URLs into one row at `showCitations` or in `source_records`. The rows stay one sentence each. The painter joins them by address.
- A join on `doc_key`, and any URL canonicalizer.
- Moving narration, `seed_for`'s twelve, or the arrow onto the document. The arrow still steps one row.
- A tap on a bar whose phrase is not in the live task. It still writes nothing. A later ticket can make that tap open the row.
- Daemon code, heat, the aim spring, screen text, and the locate find. `placeForTour` may still scroll to the current phrase.
- Running EL9 in this commit. The daemon stays down until a demo is asked.

## Read with

- `docs/plans/complete/tour_page_marks.md`
- `docs/start_the_tour.md`, "What comes back on the glass"
- `src/locate/driveTourLive.ts` — `sourced`, `concealLeft`, `launch`
- `src/locate/core.ts` — `glassMarks`, `onPage`, `lociFromProject`
- `src/locate/openSource.ts` — `openWeb`, `launchListed`
- `daemon/src/task.rs` — `hand_reachable`, `phrase_of_mark`, `is_reentry`
- `daemon/src/project.rs` — `Source`, `query_value`
