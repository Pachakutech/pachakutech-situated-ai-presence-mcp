// Screen-region math shared by every adapter. No grim, no compositor:
// a TSV in, a box out. The web adapter owns scrolling and the mark.

export type Word = {
  x: number;
  y: number;
  w: number;
  h: number;
  text: string;
  conf: number;
};

export type Line = { words: Word[] };

export type Box = { x: number; y: number; w: number; h: number };

/** `from` and `to` are the winning hit's token indexes. A line range leaves them unset. */
export type Run = { start: number; end: number; from?: number; to?: number };

export type SeekAction = { type: "accept" } | { type: "fail"; error: "quote_not_found" };

const TOKEN_CAP = 40;
const LINE_SLACK = 10;
const COLUMN_GAP = 80;
/** The highlight is the matched ink. Callers add pixels only by passing a pad. */
export const BOX_PAD = 0;
const BAND_LOW = 0.82;
const BAND_HIGH = 0.62;
/** One text line. The seat tolerates this much, and a margin mark needs a gap at least this wide. */
export const LINE_PX = 24;
/** Lines of verse drawn under a find when the end phrase is not in the photograph. */
export const VERSE_LINES = 8;
/** Tokens the glass may hold between the first and second query tokens. */
const OPENING_SKIP = 0;
/** OCR tokens a contiguous phrase may skip between later query tokens. */
const PHRASE_SKIP = 4;
/** Lines a `...` passage may span, including the anchor lines. */
const PASSAGE_LINES = 16;

/** Tesseract TSV is tab-separated, not CSV. A word like `"John` must stay one cell. */
export function parseTsv(tsv: string): Word[] {
  const words: Word[] = [];
  for (const raw of tsv.split(/\r?\n/)) {
    if (!raw || raw.startsWith("level\t")) continue;
    const cell = raw.split("\t");
    if (cell.length < 12 || cell[0] !== "5") continue;
    const text = cell.slice(11).join("\t").trim();
    if (!text || text.length > TOKEN_CAP || /[\r\n]/.test(text)) continue;
    const conf = Number(cell[10]);
    words.push({
      x: Number(cell[6]),
      y: Number(cell[7]),
      w: Number(cell[8]),
      h: Number(cell[9]),
      text,
      conf: Number.isFinite(conf) ? conf : -1,
    });
  }
  return words.filter((w) => Number.isFinite(w.x) && Number.isFinite(w.y) && w.w > 0 && w.h > 0);
}

export function isChromeWord(text: string): boolean {
  const t = text.toLowerCase();
  return t.includes("http") || t.includes("://") || t.includes("#:~:text") || t.includes(".org/") || t.includes("www.");
}

export function groupLines(words: Word[], slack = LINE_SLACK): Line[] {
  const sorted = [...words].sort((a, b) => a.y - b.y || a.x - b.x);
  const lines: Line[] = [];
  for (const word of sorted) {
    const last = lines[lines.length - 1];
    const anchor = last?.words[0]?.y;
    if (last && anchor !== undefined && Math.abs(word.y - anchor) <= slack) last.words.push(word);
    else lines.push({ words: [word] });
  }
  for (const line of lines) line.words.sort((a, b) => a.x - b.x);
  return lines;
}

function isLineNumber(text: string): boolean {
  return /^\d{2,4}$/.test(text);
}

function isSingleCapital(text: string): boolean {
  return /^[A-Z]$/.test(text);
}

function isPunctuation(text: string): boolean {
  return /^[\p{P}\p{S}]+$/u.test(text);
}

/** A line number, and a capital beside it, set off from the verse by a line-wide gap. */
function dropRightMargin(sorted: Word[]): Word[] {
  let start = sorted.length;
  for (let i = sorted.length - 1; i >= 1; i--) {
    const word = sorted[i];
    if (!isLineNumber(word.text) && !isSingleCapital(word.text)) break;
    start = i;
    const prev = sorted[i - 1];
    if (word.x - (prev.x + prev.w) >= LINE_PX) break;
  }
  if (start === sorted.length || start === 0) return sorted;
  if (!sorted.slice(start).some((word) => isLineNumber(word.text))) return sorted;
  const prev = sorted[start - 1];
  if (sorted[start].x - (prev.x + prev.w) < LINE_PX) return sorted;
  return sorted.slice(0, start);
}

/** A punctuation mark standing a line-wide gap to the left of the verse. */
function dropLeftPunct(sorted: Word[]): Word[] {
  if (sorted.length < 2 || !isPunctuation(sorted[0].text)) return sorted;
  const gap = sorted[1].x - (sorted[0].x + sorted[0].w);
  if (gap < LINE_PX) return sorted;
  return sorted.slice(1);
}

/** Drop a side of the line that is only a margin mark or a floating icon. */
export function pageWords(words: Word[]): Word[] {
  if (words.length < 2) return words;
  const sorted = [...words].sort((a, b) => a.x - b.x);
  let cut = 0;
  let biggest = 0;
  for (let i = 1; i < sorted.length; i++) {
    const gap = sorted[i].x - (sorted[i - 1].x + sorted[i - 1].w);
    if (gap > biggest) {
      biggest = gap;
      cut = i;
    }
  }
  let kept = sorted;
  if (biggest >= COLUMN_GAP) {
    const left = sorted.slice(0, cut);
    const right = sorted.slice(cut);
    const width = (side: Word[]) => side.reduce((sum, word) => sum + word.w, 0);
    kept = width(left) >= width(right) ? left : right;
  }
  return dropLeftPunct(dropRightMargin(kept));
}

/** Both columns stay. A line number and a leading mark still leave. The wider-side cut stays in `pageWords`. */
export function prepareLines(words: Word[]): Line[] {
  const lines = groupLines(words.filter((w) => !isChromeWord(w.text)));
  return lines
    .map((line) => ({ words: dropLeftPunct(dropRightMargin(line.words)) }))
    .filter((line) => line.words.length > 0);
}

export function lineText(line: Line): string {
  return line.words.map((w) => w.text).join(" ");
}

export function normalize(text: string): string {
  return text
    .toLowerCase()
    .replace(/['’]/g, "")
    .replace(/[^a-z0-9]+/g, " ")
    .trim();
}

function tokens(text: string): string[] {
  const n = normalize(text);
  return n ? n.split(" ") : [];
}

function levenshtein(a: string, b: string): number {
  if (a === b) return 0;
  if (!a.length) return b.length;
  if (!b.length) return a.length;
  const row = new Array<number>(b.length + 1);
  for (let j = 0; j <= b.length; j++) row[j] = j;
  for (let i = 1; i <= a.length; i++) {
    let prev = row[0];
    row[0] = i;
    for (let j = 1; j <= b.length; j++) {
      const cur = row[j];
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      row[j] = Math.min(row[j] + 1, row[j - 1] + 1, prev + cost);
      prev = cur;
    }
  }
  return row[b.length];
}

/**
 * Edit distance, or null when the tokens are too far apart.
 * Any word may slip by one letter. A word of four letters or more may slip
 * by two. A short word has no exact-match floor.
 */
function tokenCost(ocr: string, query: string): number | null {
  if (!ocr.length || !query.length) return null;
  if (ocr === query) return 0;
  const longer = Math.max(ocr.length, query.length);
  const dist = levenshtein(ocr, query);
  const limit = longer >= 4 ? 2 : 1;
  if (dist > limit) return null;
  return dist;
}

type Seq = { line: number; word: number; tok: string };

/** One entry per token, in the line's word order. A cell of several tokens shares one word index. */
function sequence(lines: Line[]): Seq[] {
  const seq: Seq[] = [];
  for (let line = 0; line < lines.length; line++) {
    const words = lines[line].words;
    for (let word = 0; word < words.length; word++) {
      for (const tok of tokens(words[word].text)) seq.push({ line, word, tok });
    }
  }
  return seq;
}

type Hit = { start: number; end: number; cost: number; taken: number[] };

/** Half or more of the quote's words are exact. A slip does not count. */
function halfPresent(present: number, total: number): boolean {
  return present * 2 >= total;
}

/**
 * Match `phrase` as an ordered run.
 * A slip still joins a token. The hit stays when half or more of the
 * quote's words are that same token. A slip does not count as present.
 */
function matchPhrase(seq: Seq[], from: number, phrase: string[]): Hit | null {
  if (!phrase.length || from >= seq.length) return null;
  const first = tokenCost(seq[from].tok, phrase[0]);
  if (first === null) return null;
  let cost = first;
  let present = first === 0 ? 1 : 0;
  let qi = 1;
  let skipped = 0;
  let end = from;
  const taken = [from];
  for (let i = from + 1; i < seq.length && qi < phrase.length; i++) {
    const step = tokenCost(seq[i].tok, phrase[qi]);
    if (step !== null) {
      qi++;
      skipped = 0;
      end = i;
      taken.push(i);
      cost += step;
      if (step === 0) present++;
    } else if (++skipped > (qi === 1 ? OPENING_SKIP : PHRASE_SKIP)) {
      return null;
    }
  }
  if (qi !== phrase.length || !halfPresent(present, phrase.length)) return null;
  return { start: from, end, cost, taken };
}

function allPhrases(seq: Seq[], phrase: string[]): Hit[] {
  const hits: Hit[] = [];
  for (let i = 0; i < seq.length; i++) {
    const hit = matchPhrase(seq, i, phrase);
    if (!hit) continue;
    hits.push(hit);
    i = hit.end;
  }
  return hits;
}

/** The closest alignment. Two alignments at that same distance stay ambiguous. */
function pickRun(seq: Seq[], hits: Hit[]): Run | "ambiguous" | null {
  if (!hits.length) return null;
  let best = hits[0].cost;
  for (const hit of hits) if (hit.cost < best) best = hit.cost;
  const winners = hits.filter((hit) => hit.cost === best);
  if (winners.length > 1) return "ambiguous";
  const hit = winners[0];
  const run: Run = {
    start: seq[hit.start].line,
    end: seq[hit.end].line,
    from: hit.start,
    to: hit.end,
  };
  // The tokens the alignment accepted. The run's own fields stay the line range and the span.
  Object.defineProperty(run, "taken", { value: hit.taken });
  return run;
}

/** The words the viewer's find is asked for. A passage uses the opening phrase. */
export function openingPhrase(query: string): string {
  return query.split(/\s+\.\.\.\s+/)[0]?.trim() ?? "";
}

/** The phrase after `...`. Empty when the query is a single phrase. */
export function endingPhrase(query: string): string {
  const parts = query.split(/\s+\.\.\.\s+/);
  return parts.length === 2 ? (parts[1]?.trim() ?? "") : "";
}

/**
 * 1-based page whose text contains the phrase. `text` is Poppler output with a
 * form feed between pages. A passage matches on its opening phrase.
 * Null when no page contains it. A trailing form feed is not an extra page.
 */
export function pageContaining(text: string, query: string): number | null {
  const phrase = openingPhrase(query).replace(/\s+/g, " ").trim().toLowerCase();
  if (!phrase) return null;
  const pages = text.split("\f");
  const last = pages.length - 1;
  const count = last >= 0 && pages[last] === "" ? last : pages.length;
  for (let i = 0; i < count; i++) {
    if (pages[i].replace(/\s+/g, " ").toLowerCase().includes(phrase)) return i + 1;
  }
  return null;
}

/**
 * The browser's find rectangle is the opening of a passage.
 * An OCR reading of that same opening counts as well.
 */
export function openingKnown(measured: Box | null, readOnGlass: boolean): boolean {
  if (readOnGlass) return true;
  return measured !== null && measured.w >= 8 && measured.h >= 8;
}

/** Letters of one OCR cell. A non-letter is dropped. It is not a boundary. */
function cellLetters(text: string): string {
  return text.toLowerCase().replace(/[^a-z0-9]/g, "");
}

/** Letters inside one cell that belong to no word: before it, between its words, and after it. */
const CELL_GAP = 2;

type Cell = { letters: string; seqStart: number; seqEnd: number };

type Take = { words: number; present: number; cost: number };

/**
 * The token walk splits a cell on every non-letter. These cells keep the
 * letters in order so a later fit can read several words out of one cell.
 * The indexes stay on that token walk. A drift between the two reads drops
 * the cells, and the token walk is all that runs.
 */
function cellsAligned(seq: Seq[], lines: Line[]): Cell[] {
  const cells: Cell[] = [];
  let cursor = 0;
  for (let i = 0; i < lines.length; i++) {
    const lineStart = cursor;
    while (cursor < seq.length && seq[cursor].line === i) cursor++;
    let walked = 0;
    const lineCells: Cell[] = [];
    for (const word of lines[i].words) {
      const parts = tokens(word.text);
      if (!parts.length) continue;
      const seqStart = lineStart + walked;
      walked += parts.length;
      const letters = cellLetters(word.text);
      if (!letters) continue;
      lineCells.push({ letters, seqStart, seqEnd: lineStart + walked - 1 });
    }
    if (walked !== cursor - lineStart) return [];
    cells.push(...lineCells);
  }
  if (cursor !== seq.length) return [];
  return cells;
}

/**
 * Words of `phrase` that this cell can hold, in order.
 * A word is a span of the cell's letters, within `tokenCost`. A gap of at
 * most `CELL_GAP` letters may sit before the first word, between words, and
 * after the last word. A word does not start in the next cell.
 */
function takesInCell(letters: string, phrase: string[]): Take[] {
  if (!letters || !phrase.length) return [];
  const n = letters.length;
  const bags = new Map<string, Map<number, number>>();
  const bagAt = (words: number, pos: number): Map<number, number> => {
    const key = `${words}:${pos}`;
    let bag = bags.get(key);
    if (!bag) {
      bag = new Map();
      bags.set(key, bag);
    }
    return bag;
  };
  bagAt(0, 0).set(0, 0);
  const reachable: number[][] = Array.from({ length: phrase.length + 1 }, () => []);
  reachable[0].push(0);
  for (let words = 0; words < phrase.length; words++) {
    const positions = reachable[words];
    if (!positions.length) break;
    const word = phrase[words];
    const minLen = Math.max(1, word.length - 2);
    const seen = new Set<number>();
    for (const pos of positions) {
      const bag = bagAt(words, pos);
      for (const [present, cost] of bag) {
        for (let gap = 0; gap <= CELL_GAP; gap++) {
          const start = pos + gap;
          if (start >= n) break;
          const maxLen = Math.min(n - start, word.length + 2);
          for (let len = minLen; len <= maxLen; len++) {
            const step = tokenCost(letters.slice(start, start + len), word);
            if (step === null) continue;
            const nextPos = start + len;
            const nextPresent = present + (step === 0 ? 1 : 0);
            const nextCost = cost + step;
            const nextBag = bagAt(words + 1, nextPos);
            const prev = nextBag.get(nextPresent);
            if (prev === undefined || nextCost < prev) nextBag.set(nextPresent, nextCost);
            if (!seen.has(nextPos)) {
              seen.add(nextPos);
              reachable[words + 1].push(nextPos);
            }
          }
        }
      }
    }
  }
  const takes: Take[] = [];
  for (let words = 1; words <= phrase.length; words++) {
    const merged = new Map<number, number>();
    for (const pos of reachable[words]) {
      if (n - pos > CELL_GAP) continue;
      const bag = bags.get(`${words}:${pos}`);
      if (!bag) continue;
      for (const [present, cost] of bag) {
        const prev = merged.get(present);
        if (prev === undefined || cost < prev) merged.set(present, cost);
      }
    }
    for (const [present, cost] of merged) takes.push({ words, present, cost });
  }
  return takes;
}

/**
 * The token walk missed. Read each cell's own letters, in line order.
 * A cell takes one or more remaining words, and the next cell continues.
 * A cell that takes none ends this start. The cost is the sum of the slips.
 */
function gluedPhrases(cells: Cell[], phrase: string[]): Hit[] {
  const hits: Hit[] = [];
  const total = phrase.length;
  if (!total || !cells.length) return hits;
  const cache = new Map<string, Take[]>();
  const takesFrom = (index: number, from: number): Take[] => {
    const key = `${index}:${from}`;
    const saved = cache.get(key);
    if (saved) return saved;
    const found = takesInCell(cells[index].letters, phrase.slice(from));
    cache.set(key, found);
    return found;
  };
  for (let start = 0; start < cells.length; start++) {
    let states: Map<number, number>[] = Array.from({ length: total + 1 }, () => new Map());
    states[0].set(0, 0);
    let best: { cell: number; cost: number; present: number } | null = null;
    const last = Math.min(cells.length - 1, start + total - 1);
    for (let index = start; index <= last; index++) {
      const next: Map<number, number>[] = Array.from({ length: total + 1 }, () => new Map());
      let grew = false;
      for (let words = 0; words < total; words++) {
        if (states[words].size === 0) continue;
        const options = takesFrom(index, words);
        if (!options.length) continue;
        for (const [present, cost] of states[words]) {
          for (const take of options) {
            const nextWords = words + take.words;
            if (nextWords > total) continue;
            const nextPresent = present + take.present;
            const nextCost = cost + take.cost;
            const have = next[nextWords].get(nextPresent);
            if (have === undefined || nextCost < have) next[nextWords].set(nextPresent, nextCost);
            grew = true;
          }
        }
      }
      if (!grew) break;
      states = next;
      for (const [present, cost] of states[total]) {
        if (!halfPresent(present, total)) continue;
        if (
          !best ||
          cost < best.cost ||
          (cost === best.cost && present > best.present) ||
          (cost === best.cost && present === best.present && index < best.cell)
        ) {
          best = { cell: index, cost, present };
        }
      }
    }
    if (!best) continue;
    const taken: number[] = [];
    for (let token = cells[start].seqStart; token <= cells[best.cell].seqEnd; token++) taken.push(token);
    hits.push({ start: cells[start].seqStart, end: cells[best.cell].seqEnd, cost: best.cost, taken });
    start = best.cell;
  }
  return hits;
}

/**
 * A query is a phrase, or `start ... end` for a passage. The passage unions
 * every line from the first anchor through the second, and nothing past it.
 * Several alignments keep the closest. Two at that same distance stay ambiguous.
 * One token per word is the hit. A cell's own letters are read only when that walk misses.
 */
export function findRun(lines: Line[], query: string): Run | "ambiguous" | null {
  const parts = query
    .split(/\s+\.\.\.\s+/)
    .map((part) => tokens(part))
    .filter((part) => part.length > 0);
  if (!parts.length || parts.length > 2) return null;
  const seq = sequence(lines);
  const cells = cellsAligned(seq, lines);
  const hitsOf = (phrase: string[]): Hit[] => {
    const tokenHits = allPhrases(seq, phrase);
    if (tokenHits.length) return tokenHits;
    return gluedPhrases(cells, phrase);
  };
  if (parts.length === 1) return pickRun(seq, hitsOf(parts[0]));
  const lefts = hitsOf(parts[0]);
  const rights = hitsOf(parts[1]);
  const pairs: Hit[] = [];
  for (const left of lefts) {
    const right = rights.find((hit) => hit.start > left.end && seq[hit.end].line - seq[left.start].line < PASSAGE_LINES);
    if (right) {
      pairs.push({
        start: left.start,
        end: right.end,
        cost: left.cost + right.cost,
        taken: [...left.taken, ...right.taken],
      });
    }
  }
  return pickRun(seq, pairs);
}

function cluster(lines: Line[], start: number, end: number): Word[] {
  const words: Word[] = [];
  for (let i = start; i <= end; i++) words.push(...pageWords(lines[i].words));
  return words;
}

function hasSpan(run: Run): run is Run & { from: number; to: number } {
  return typeof run.from === "number" && typeof run.to === "number";
}

function acceptedWords(run: Run, seq: Seq[]): Set<string> {
  const taken = (run as { taken?: readonly number[] }).taken;
  const keys = new Set<string>();
  const mark = (token: number) => {
    const entry = seq[token];
    if (entry) keys.add(`${entry.line}:${entry.word}`);
  };
  if (taken) {
    for (const token of taken) mark(token);
    return keys;
  }
  if (run.from !== undefined) mark(run.from);
  if (run.to !== undefined) mark(run.to);
  return keys;
}

function splitAtGap(line: Line, indexes: number[]): number[][] {
  if (!indexes.length) return [];
  const ordered = [...indexes].sort((a, b) => line.words[a].x - line.words[b].x || a - b);
  const pieces: number[][] = [[ordered[0]]];
  for (let i = 1; i < ordered.length; i++) {
    const prev = line.words[ordered[i - 1]];
    const next = line.words[ordered[i]];
    if (next.x - (prev.x + prev.w) >= COLUMN_GAP) pieces.push([ordered[i]]);
    else pieces[pieces.length - 1].push(ordered[i]);
  }
  return pieces;
}

function horizontal(line: Line, indexes: number[]): { left: number; right: number } {
  let left = Infinity;
  let right = -Infinity;
  for (const index of indexes) {
    const word = line.words[index];
    left = Math.min(left, word.x);
    right = Math.max(right, word.x + word.w);
  }
  return { left, right };
}

/**
 * Words that own a token in the hit. A column gap splits one line into pieces.
 * A piece stays when it holds a token the alignment accepted, when it is the
 * only piece on that line, or when its span meets a kept piece on the line above.
 */
function wordsOfRun(lines: Line[], run: Run & { from: number; to: number }): Word[] {
  const seq = sequence(lines);
  const from = Math.min(run.from, run.to);
  const to = Math.max(run.from, run.to);
  const accepted = acceptedWords(run, seq);
  const owned = new Map<number, number[]>();
  const seen = new Set<string>();
  for (let token = from; token <= to && token < seq.length; token++) {
    if (token < 0) continue;
    const entry = seq[token];
    const key = `${entry.line}:${entry.word}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const list = owned.get(entry.line);
    if (list) list.push(entry.word);
    else owned.set(entry.line, [entry.word]);
  }
  const kept: Word[] = [];
  let previous: { left: number; right: number }[] = [];
  for (let line = run.start; line <= run.end && line < lines.length; line++) {
    const pieces = splitAtGap(lines[line], owned.get(line) ?? []);
    const staying: { left: number; right: number }[] = [];
    for (const piece of pieces) {
      const holds = piece.some((index) => accepted.has(`${line}:${index}`));
      const span = horizontal(lines[line], piece);
      const meets = previous.some((prior) => span.left < prior.right && prior.left < span.right);
      if (!holds && pieces.length !== 1 && !meets) continue;
      staying.push(span);
      for (const index of piece) kept.push(lines[line].words[index]);
    }
    previous = staying;
  }
  return kept;
}

function barWords(lines: Line[], run: Run): Word[] {
  return hasSpan(run) ? wordsOfRun(lines, run) : cluster(lines, run.start, run.end);
}

/**
 * The box is the matched ink. `pad` is added only when a caller passes it.
 * The default is 0. Only the window clamps the box.
 */
export function unionBox(lines: Line[], run: Run, pad: number, bounds: { w: number; h: number }): Box | null {
  const words = barWords(lines, run);
  if (!words.length) return null;
  let top = Math.min(...words.map((w) => w.y)) - pad;
  let bottom = Math.max(...words.map((w) => w.y + w.h)) + pad;
  let left = Math.min(...words.map((w) => w.x)) - pad;
  let right = Math.max(...words.map((w) => w.x + w.w)) + pad;

  left = Math.max(0, left);
  top = Math.max(0, top);
  right = Math.min(bounds.w, right);
  bottom = Math.min(bounds.h, bottom);
  const w = Math.round(right - left);
  const h = Math.round(bottom - top);
  if (w < 8 || h < 8) return null;
  return { x: Math.round(left), y: Math.round(top), w, h };
}

export function shiftBox(box: Box, origin: { x: number; y: number }): Box {
  return { x: box.x + origin.x, y: box.y + origin.y, w: box.w, h: box.h };
}

export function toUv(box: Box, screen: { w: number; h: number }): { u: number; v: number; w: number; h: number } {
  const clamp = (n: number) => Math.min(1, Math.max(0, n));
  return {
    u: clamp(box.x / screen.w),
    v: clamp(box.y / screen.h),
    w: clamp(box.w / screen.w),
    h: clamp(box.h / screen.h),
  };
}

/** `low` is glued to the bottom or more than a line below the seat. `high` is more than a line above it. The band between, with one line of slack, is the seat. */
export function bandOf(box: Box, windowH: number, pad: number): "ok" | "low" | "high" {
  const center = box.y + box.h / 2;
  const seatTop = BAND_HIGH * windowH;
  const seatBottom = BAND_LOW * windowH;
  if (box.y + box.h > windowH - (pad + LINE_PX) || center > seatBottom + LINE_PX) return "low";
  if (center < seatTop - LINE_PX) return "high";
  return "ok";
}

function lineTop(line: Line): number {
  return Math.min(...line.words.map((word) => word.y));
}

function lineBottom(line: Line): number {
  return Math.max(...line.words.map((word) => word.y + word.h));
}

function overlaps(a0: number, a1: number, b0: number, b1: number): boolean {
  return a0 < b1 && b0 < a1;
}

function sharesColumn(line: Line, rect: Box): boolean {
  return line.words.some((word) => overlaps(word.x, word.x + word.w, rect.x, rect.x + rect.w));
}

/** The line whose ink meets the find rectangle. */
export function lineOverlapping(lines: Line[], rect: Box): number | null {
  const index = lines.findIndex(
    (line) => overlaps(lineTop(line), lineBottom(line), rect.y, rect.y + rect.h) && sharesColumn(line, rect),
  );
  return index >= 0 ? index : null;
}

/**
 * Opening through end, when the end phrase is in the photograph and the full
 * passage query is not. The find rectangle supplies the opening line when OCR
 * did not read it. A span of `PASSAGE_LINES` or an end above the opening is refused.
 */
export function passageSpan(lines: Line[], query: string, placed: Box | null): Run | null {
  const endPhrase = endingPhrase(query);
  if (!endPhrase) return null;
  const endHit = findRun(lines, endPhrase);
  if (!endHit || endHit === "ambiguous") return null;
  const openHit = findRun(lines, openingPhrase(query));
  const start =
    openHit && openHit !== "ambiguous" ? openHit.start : placed ? lineOverlapping(lines, placed) : null;
  if (start === null) return null;
  if (endHit.end < start || endHit.end - start >= PASSAGE_LINES) return null;
  return { start, end: endHit.end };
}

/**
 * The verse under a find whose end phrase is not in the photograph.
 * A gap wider than two line-heights stops the walk, and so does `VERSE_LINES`.
 */
export function verseUnder(lines: Line[], rect: Box): Run | null {
  const start = lineOverlapping(lines, rect);
  if (start === null) return null;
  const height = Math.max(LINE_PX, lineBottom(lines[start]) - lineTop(lines[start]));
  let end = start;
  while (end + 1 < lines.length && end - start + 1 < VERSE_LINES) {
    const next = lines[end + 1];
    if (!sharesColumn(next, rect)) break;
    if (lineTop(next) - lineBottom(lines[end]) > height * 2) break;
    end += 1;
  }
  return { start, end };
}

export function neighborTexts(lines: Line[], run: Run): string[] {
  const out: string[] = [];
  if (run.start > 0) out.push(lineText({ words: pageWords(lines[run.start - 1].words) }));
  if (run.end + 1 < lines.length) out.push(lineText({ words: pageWords(lines[run.end + 1].words) }));
  return out.filter((text) => text.length > 0);
}

/** A neighbor leaks into the crop when one of its distinctive words is in there. */
export function leaksLine(blob: string, line: string): boolean {
  const blobNorm = normalize(blob);
  const long = tokens(line).filter((tok) => tok.length >= 6);
  if (long.length) return long.some((tok) => blobNorm.includes(tok));
  const whole = normalize(line);
  return whole.length > 0 && blobNorm.includes(whole);
}

export function queryInBlob(blob: string, query: string): boolean {
  const parts = query
    .split(/\s+\.\.\.\s+/)
    .map((part) => tokens(part))
    .filter((part) => part.length > 0);
  if (!parts.length) return false;
  const seq = tokens(blob).map((tok, word) => ({ line: 0, word, tok }));
  return parts.every((phrase) => allPhrases(seq, phrase).length > 0);
}

export function cropOk(blob: string, query: string, neighbors: string[]): boolean {
  if (!queryInBlob(blob, query)) return false;
  return !neighbors.some((line) => leaksLine(blob, line));
}

function wordsOnLine(lines: Line[], run: Run, index: number): Word[] {
  if (!hasSpan(run)) return pageWords(lines[index].words);
  const bar = wordsOfRun(lines, run);
  return bar.filter((word) => lines[index].words.includes(word));
}

export function matchedText(lines: Line[], run: Run): string {
  const bits: string[] = [];
  for (let i = run.start; i <= run.end; i++) bits.push(lineText({ words: wordsOnLine(lines, run, i) }));
  return bits.join(" ");
}

export function meanConfidence(lines: Line[], run: Run): number {
  const words = barWords(lines, run).filter((w) => w.conf >= 0);
  if (!words.length) return 0;
  const mean = words.reduce((sum, w) => sum + w.conf, 0) / words.length / 100;
  return Math.min(1, Math.max(0, mean));
}

/** The mark drops when its box enters this fraction of the window, top or bottom. */
export const EDGE_BAND = 0.05;
/** The tour's find string. The same cut as the task seed. */
const OPENING_CHARS = 200;

export type HandName = "skip" | "accept" | "deny";

export type GlassLocus = {
  phraseId: string;
  opening: string;
  hand: HandName;
  current: boolean;
};

export type Uv = { u: number; v: number; w: number; h: number };

export type GlassMark = Uv & {
  phraseId: string;
  color: "yellow" | "green" | "red";
};

export function handColor(hand: HandName): GlassMark["color"] {
  if (hand === "accept") return "green";
  if (hand === "deny") return "red";
  return "yellow";
}

function glassField(text: string): string {
  return text.replace(/[\r\n]+/g, " ").replace(/"/g, "'");
}

/** The measured union, before the paint pad. The quote is the query this pass used. */
export function glassDeclareLine(phraseId: string, quote: string, firstLine: string, lastLine: string, box: Box): string {
  return `[glass] ${phraseId} "${glassField(quote)}" lines "${glassField(firstLine)}" .. "${glassField(lastLine)}" union ${box.w}x${box.h} at ${box.x},${box.y}`;
}

function placeGlass(hits: GlassMark[], locus: GlassLocus, lines: Line[], screen: { w: number; h: number }): void {
  if (!locus.opening.trim()) return;
  if (hits.some((mark) => mark.phraseId === locus.phraseId)) return;
  const run = findRun(lines, locus.opening);
  if (!run || run === "ambiguous") return;
  const box = unionBox(lines, run, 0, screen);
  if (!box || screen.w <= 0 || screen.h <= 0) return;
  const first = lineText({ words: wordsOnLine(lines, run, run.start) });
  const last = lineText({ words: wordsOnLine(lines, run, run.end) });
  console.error(glassDeclareLine(locus.phraseId, locus.opening, first, last, box));
  hits.push({
    phraseId: locus.phraseId,
    color: handColor(locus.hand),
    u: box.x / screen.w,
    v: box.y / screen.h,
    w: box.w / screen.w,
    h: box.h / screen.h,
  });
}

/** Current locus first, then the other loci on the page. A miss is absent from this list. */
export function glassMarks(loci: GlassLocus[], lines: Line[], screen: { w: number; h: number }): GlassMark[] {
  const hits: GlassMark[] = [];
  const current = loci.find((locus) => locus.current);
  if (current) placeGlass(hits, current, lines, screen);
  for (const locus of loci) {
    if (locus.current) continue;
    placeGlass(hits, locus, lines, screen);
  }
  return hits;
}

export type OpenPage = { kind: "web" } | { kind: "pdf"; page: number };

/** A web source keeps every locus. A PDF locus stays when its page is the one open. */
export function onPage<T extends { page: number | null }>(loci: readonly T[], open: OpenPage): T[] {
  if (open.kind === "web") return loci.slice();
  return loci.filter((locus) => locus.page === open.page);
}

/** One row of the project. The address is the stored reference, compared as that string. */
export type DocumentSource = { sourceId: string; reference: string };

/**
 * Every locus whose row names the open row's address.
 * Kind is not part of the match. A trailing slash, a scheme, and a fragment stay in the string.
 */
export function lociOnDocument<T extends { sourceId: string }>(
  loci: readonly T[],
  sources: readonly DocumentSource[],
  openSourceId: string,
): T[] {
  const open = sources.find((source) => source.sourceId === openSourceId);
  if (!open) return [];
  const same = new Set<string>();
  for (const source of sources) {
    if (source.reference === open.reference) same.add(source.sourceId);
  }
  return loci.filter((locus) => same.has(locus.sourceId));
}

/**
 * The list the painter searches. A missing source list keeps the open row.
 * A source list, including an empty one, is the document. No open row keeps every locus.
 */
export function documentRows<T extends { sourceId: string }>(
  loci: readonly T[],
  sources: readonly DocumentSource[] | null,
  openSourceId: string | null,
): T[] {
  if (sources && openSourceId) return lociOnDocument(loci, sources, openSourceId);
  if (!openSourceId) return loci.slice();
  return loci.filter((locus) => locus.sourceId === openSourceId);
}

export type SourcedLocus = {
  phraseId: string;
  sourceId: string;
  opening: string;
  page: number | null;
  hand: HandName;
};

export function openingWords(words: string): string {
  return Array.from(words).slice(0, OPENING_CHARS).join("");
}

function pageNumber(value: unknown): number | null {
  if (typeof value === "number" && Number.isInteger(value) && value >= 0) return value;
  if (typeof value === "string" && value.trim()) {
    const parsed = Number(value);
    if (Number.isInteger(parsed) && parsed >= 0) return parsed;
  }
  return null;
}

function handFromRegister(register: unknown): Map<string, HandName> {
  const hands = new Map<string, HandName>();
  if (!register || typeof register !== "object") return hands;
  const book = register as Record<string, unknown>;
  for (const name of ["skip", "accept", "deny"] as const) {
    const rows = book[name];
    if (!Array.isArray(rows)) continue;
    for (const row of rows) {
      if (!row || typeof row !== "object") continue;
      const fields = row as { phraseId?: unknown; locusId?: unknown };
      const id = typeof fields.phraseId === "string" && fields.phraseId ? fields.phraseId : fields.locusId;
      if (typeof id === "string" && id) hands.set(id, name);
    }
  }
  return hands;
}

/** The open project's loci. A locus the register has not entered is skip. */
export function lociFromProject(detail: { loci?: unknown; register?: unknown }): SourcedLocus[] {
  const rows = Array.isArray(detail.loci) ? detail.loci : [];
  const hands = handFromRegister(detail.register);
  const loci: SourcedLocus[] = [];
  for (const row of rows) {
    if (!row || typeof row !== "object") continue;
    const fields = row as { locusId?: unknown; sourceId?: unknown; words?: unknown; page?: unknown };
    const phraseId = typeof fields.locusId === "string" ? fields.locusId : "";
    if (!phraseId) continue;
    const words = typeof fields.words === "string" ? fields.words : "";
    loci.push({
      phraseId,
      sourceId: typeof fields.sourceId === "string" ? fields.sourceId : "",
      opening: openingWords(words),
      page: pageNumber(fields.page),
      hand: hands.get(phraseId) ?? "skip",
    });
  }
  return loci;
}

export type HeldMark = { phraseId: string; box: Uv };

/** A measured edge inside this fraction of the shown edge is the same line, jitter included. */
const BAR_TRACK = 0.1;
/** A union larger than this multiple of the shown area is a different reading. Declare that reading. */
const BAR_JUMP = 1.8;
/** Room for a UV product. A tenth of a pixel on this panel is much larger. */
const BAR_EPS = 1e-9;

function boxArea(box: Uv): number {
  return box.w * box.h;
}

function copyBox(box: Uv): Uv {
  return { u: box.u, v: box.v, w: box.w, h: box.h };
}

function withinTrack(delta: number, span: number): boolean {
  return Math.abs(delta) <= span * BAR_TRACK + BAR_EPS;
}

function unionUv(a: Uv, b: Uv): Uv {
  const u = Math.min(a.u, b.u);
  const v = Math.min(a.v, b.v);
  const right = Math.max(a.u + a.w, b.u + b.w);
  const bottom = Math.max(a.v + a.h, b.v + b.h);
  return { u, v, w: right - u, h: bottom - v };
}

export type SettleName = "track" | "top" | "line" | "end" | "wide" | "column" | "narrow" | "jump" | "union" | "hold";

const PANEL_H = 1080;

function pixelTop(box: Uv, screenH: number): number {
  return box.v * screenH;
}

function pixelBottom(box: Uv, screenH: number): number {
  return (box.v + box.h) * screenH;
}

function sameLine(a: number, b: number): boolean {
  return Math.abs(a - b) <= LINE_PX;
}

function columnAgrees(shown: Uv, measured: Uv): boolean {
  return withinTrack(measured.u - shown.u, shown.w) && withinTrack(measured.w - shown.w, shown.w);
}

/** The new top is above the shown top by more than the tenth. */
function grewUp(shown: Uv, measured: Uv): boolean {
  return measured.v < shown.v - shown.h * BAR_TRACK - BAR_EPS;
}

/** The new top is below the shown top by more than the tenth. */
function droppedTop(shown: Uv, measured: Uv): boolean {
  return measured.v > shown.v + shown.h * BAR_TRACK + BAR_EPS;
}

function topRepeated(prior: Uv | null, measured: Uv, shown: Uv): boolean {
  return prior != null && withinTrack(measured.v - prior.v, shown.h);
}

function widthRepeated(prior: Uv | null, measured: Uv, shown: Uv): boolean {
  return prior != null && withinTrack(measured.u - prior.u, shown.w) && withinTrack(measured.w - prior.w, shown.w);
}

function wider(shown: Uv, measured: Uv): boolean {
  return measured.w > shown.w * (1 + BAR_TRACK) + BAR_EPS;
}

function narrower(shown: Uv, measured: Uv): boolean {
  return measured.w < shown.w * (1 - BAR_TRACK) - BAR_EPS;
}

function insideBox(shown: Uv, measured: Uv): boolean {
  return (
    measured.u >= shown.u - BAR_EPS &&
    measured.v >= shown.v - BAR_EPS &&
    measured.u + measured.w <= shown.u + shown.w + BAR_EPS &&
    measured.v + measured.h <= shown.v + shown.h + BAR_EPS
  );
}

/**
 * The rectangle to declare when a phrase already has a box, and which rule chose it.
 * A move within a tenth on every edge tracks.
 * A shared bottom in the same column does not grow upward. A lower top replaces the bar when `prior` measured it too.
 * A bottom more than a line above the shown bottom, inside that box, missed the phrase end.
 * Tops and bottoms on the same lines do not grow wider. A narrower width replaces the bar when it repeats.
 * A jump to a wider box keeps the shown column. Any other jump past 1.8 times the area takes the new box.
 * Anything left is the fresh union of this frame with the shown box. `prior` is the previous frame's measurement.
 */
export function settleRule(
  shown: Uv,
  measured: Uv,
  screen: { w: number; h: number } = { w: 1920, h: 1080 },
  prior: Uv | null = null,
  hold = false,
): { name: SettleName; box: Uv } {
  if (hold) return { name: "hold", box: copyBox(shown) };
  const screenH = screen.h > 0 ? screen.h : PANEL_H;
  const tracks =
    withinTrack(measured.u - shown.u, shown.w) &&
    withinTrack(measured.v - shown.v, shown.h) &&
    withinTrack(measured.w - shown.w, shown.w) &&
    withinTrack(measured.h - shown.h, shown.h);
  if (tracks) return { name: "track", box: copyBox(measured) };

  const bottoms = sameLine(pixelBottom(shown, screenH), pixelBottom(measured, screenH));
  const tops = sameLine(pixelTop(shown, screenH), pixelTop(measured, screenH));
  const column = columnAgrees(shown, measured);
  if (bottoms && column && grewUp(shown, measured)) return { name: "top", box: copyBox(shown) };
  if (bottoms && column && droppedTop(shown, measured)) {
    if (topRepeated(prior, measured, shown)) return { name: "line", box: copyBox(measured) };
    return { name: "top", box: copyBox(shown) };
  }
  if (pixelBottom(shown, screenH) - pixelBottom(measured, screenH) > LINE_PX && insideBox(shown, measured)) {
    return { name: "end", box: copyBox(shown) };
  }
  if (tops && bottoms && wider(shown, measured)) return { name: "wide", box: copyBox(shown) };
  if (tops && bottoms && narrower(shown, measured)) {
    if (widthRepeated(prior, measured, shown)) return { name: "narrow", box: copyBox(measured) };
    return { name: "column", box: copyBox(shown) };
  }

  const union = unionUv(shown, measured);
  if (boxArea(union) > boxArea(shown) * BAR_JUMP + BAR_EPS) {
    if (wider(shown, measured)) return { name: "wide", box: copyBox(shown) };
    if (narrower(shown, measured)) {
      if (widthRepeated(prior, measured, shown)) return { name: "narrow", box: copyBox(measured) };
      return { name: "column", box: copyBox(shown) };
    }
    return { name: "jump", box: copyBox(measured) };
  }
  if (
    Math.abs(union.u - shown.u) <= BAR_EPS &&
    Math.abs(union.v - shown.v) <= BAR_EPS &&
    Math.abs(union.w - shown.w) <= BAR_EPS &&
    Math.abs(union.h - shown.h) <= BAR_EPS
  ) {
    return { name: "union", box: copyBox(shown) };
  }
  return { name: "union", box: union };
}

/** The box from `settleRule`. */
export function settleBox(
  shown: Uv,
  measured: Uv,
  screen: { w: number; h: number } = { w: 1920, h: 1080 },
  prior: Uv | null = null,
): Uv {
  return settleRule(shown, measured, screen, prior).box;
}

export function settleLine(name: SettleName, shown: Box, measured: Box, scrollTop: number | null): string {
  const scroll = scrollTop == null || !Number.isFinite(scrollTop) ? "?" : String(Math.round(scrollTop));
  return `[glass] settle ${name} shown ${shown.w}x${shown.h} at ${shown.x},${shown.y} measured ${measured.w}x${measured.h} at ${measured.x},${measured.y} scroll ${scroll}`;
}

/** Screen pixels for a UV box. The glass log prints these, not the fractions. */
export function uvPixels(box: Uv, screenW: number, screenH: number): Box {
  return {
    x: Math.round(box.u * screenW),
    y: Math.round(box.v * screenH),
    w: Math.round(box.w * screenW),
    h: Math.round(box.h * screenH),
  };
}

/** A reading that sees the phrase moves its mark. A miss leaves the placed box.
 * `frozen` keeps the box from the moment the hover row opened. */
export function keepHeld(
  held: HeldMark[],
  seen: (Uv & { phraseId: string })[],
  frozen: ReadonlySet<string> = new Set(),
): HeldMark[] {
  const next = held.map((mark) => {
    if (frozen.has(mark.phraseId)) return mark;
    const hit = seen.find((row) => row.phraseId === mark.phraseId);
    if (!hit) return mark;
    return { phraseId: mark.phraseId, box: { u: hit.u, v: hit.v, w: hit.w, h: hit.h } };
  });
  for (const hit of seen) {
    if (next.some((mark) => mark.phraseId === hit.phraseId)) continue;
    next.push({ phraseId: hit.phraseId, box: { u: hit.u, v: hit.v, w: hit.w, h: hit.h } });
  }
  return next;
}

/** Positive dy scrolls the document down, so the ink moves up. A zero delta leaves the mark. */
export function followScroll(mark: Uv, dyPx: number, screenH: number): Uv | "drop" {
  if (!(screenH > 0) || dyPx === 0) return mark;
  const next = { ...mark, v: mark.v - dyPx / screenH };
  if (next.v < EDGE_BAND || next.v + next.h > 1 - EDGE_BAND) return "drop";
  return next;
}

/** Columns from one screen-text message, grouped into lines for findRun. */
export function linesFromColumns(text: string[], x: number[], y: number[], w: number[], h: number[]): Line[] {
  const words: Word[] = [];
  const n = Math.min(text.length, x.length, y.length, w.length, h.length);
  for (let i = 0; i < n; i++) {
    if (!text[i] || !(w[i] > 0) || !(h[i] > 0)) continue;
    words.push({ x: x[i], y: y[i], w: w[i], h: h[i], text: text[i], conf: 1 });
  }
  return groupLines(words);
}

/** How long the daemon offers one desktop message. A tour opening does not end when this runs out. */
export const GLASS_READ_MS = 8000;

/** Painted samples of the sampler already running. A blank sheet does not count. */
const PAINTED_BEAT = 2;

/**
 * True when this copy started after the settle.
 * The message was posted `ageMs` ago, and the copy plus the read took `workedMs`,
 * so the capture began `ageMs + workedMs` before `nowMs`.
 */
export function capturedAfterSettle(nowMs: number, settleMs: number, ageMs: number, workedMs: number): boolean {
  if (![nowMs, settleMs, ageMs, workedMs].every((value) => Number.isFinite(value))) return false;
  if (ageMs < 0 || workedMs < 0) return false;
  return nowMs - ageMs - workedMs > settleMs;
}

export type GlassFrame = {
  fresh?: boolean;
  seq?: number;
  ageMs?: number | null;
  workedMs?: number | null;
  width?: number;
  height?: number;
  text?: string[];
  x?: number[];
  y?: number[];
  w?: number[];
  h?: number[];
};

/** A flat field has no words. The page is still painting. */
export function sheetUnpainted(frame: GlassFrame): boolean {
  const text = frame.text ?? [];
  for (const word of text) {
    if (word && word.trim()) return false;
  }
  return true;
}

/**
 * A desktop frame whose capture started after the settle.
 * A frame from before the settle is left unused. A blank sheet is left unused.
 * When `holds` is set, a frame that already contains the sentence is the box.
 * A painted frame that does not waits for the next sample of this same sampler.
 * Without `open`, two painted misses end the wait, and so does `waitMs`.
 * With `open`, the wait stays while that callback is true. Painted misses do not end it, and the clock does not end it.
 * `onSample` sees each new post-settle sample of an open wait, including the one that holds the sentence.
 */
export async function frameAfterSettle(
  settleMs: number,
  query: () => Promise<GlassFrame>,
  now: () => number,
  sleep: (ms: number) => Promise<void>,
  waitMs = GLASS_READ_MS,
  pollMs = 100,
  holds?: (frame: GlassFrame) => boolean,
  open?: () => boolean | Promise<boolean>,
  onSample?: (frame: GlassFrame) => void | Promise<void>,
): Promise<GlassFrame | null> {
  const deadline = settleMs + waitMs;
  const seen = new Set<number>();
  let misses = 0;
  let lastMiss: GlassFrame | null = null;
  const staying = open != null;
  const note = async (frame: GlassFrame) => {
    if (!onSample) return;
    const seq = frame.seq;
    if (typeof seq === "number") {
      if (seen.has(seq)) return;
      seen.add(seq);
    }
    await onSample(frame);
  };
  for (;;) {
    if (staying && !(await open())) return null;
    const frame = await query();
    const age = typeof frame.ageMs === "number" ? frame.ageMs : null;
    const worked = typeof frame.workedMs === "number" ? frame.workedMs : null;
    const after =
      frame.fresh === true && age !== null && worked !== null && capturedAfterSettle(now(), settleMs, age, worked);
    if (after && holds?.(frame)) {
      if (staying) await note(frame);
      return frame;
    }
    if (after && !sheetUnpainted(frame)) {
      if (!holds) return frame;
      const seq = frame.seq;
      if (typeof seq === "number" && !seen.has(seq)) {
        seen.add(seq);
        misses += 1;
        lastMiss = frame;
        if (staying) await onSample?.(frame);
        if (!staying && misses >= PAINTED_BEAT) return frame;
      }
    }
    if (!staying && now() >= deadline) return holds ? lastMiss : null;
    await sleep(pollMs);
  }
}

/**
 * The current phrase on one desktop reading. A miss, including an ambiguous line, is absent.
 * `mask` keeps the words inside the latched viewer before the lines are built. The tour passes it.
 * Width and height stay the output size. Without `mask` the reading is the whole frame.
 */
export function glassPhraseBox(
  phraseId: string,
  opening: string,
  frame: GlassFrame,
  mask?: ViewerGlass,
): Uv | null {
  const width = frame.width ?? 0;
  const height = frame.height ?? 0;
  if (!(width > 0) || !(height > 0)) return null;
  const kept = mask
    ? columnsInsideViewer(frame.text ?? [], frame.x ?? [], frame.y ?? [], frame.w ?? [], frame.h ?? [], mask)
    : {
        text: frame.text ?? [],
        x: frame.x ?? [],
        y: frame.y ?? [],
        w: frame.w ?? [],
        h: frame.h ?? [],
      };
  const marks = glassMarks(
    [{ phraseId, opening, hand: "skip", current: true }],
    linesFromColumns(kept.text, kept.x, kept.y, kept.w, kept.h),
    { w: width, h: height },
  );
  const hit = marks.find((mark) => mark.phraseId === phraseId);
  if (!hit) return null;
  return { u: hit.u, v: hit.v, w: hit.w, h: hit.h };
}

/**
 * What to do after one photograph of a view the viewer has already placed.
 * A missing phrase stops. A phrase on the glass is the box, high or low.
 */
export function seek(placement: { band: "ok" | "low" | "high" } | null): SeekAction {
  if (!placement) return { type: "fail", error: "quote_not_found" };
  return { type: "accept" };
}

export function fingerprint(lines: Line[]): string {
  return lines
    .slice(0, 6)
    .map((line) => normalize(lineText(line)))
    .join("|");
}

/** The center sits inside the rectangle. A center on the far edge is outside. */
function centerIn(word: Word, rect: Box): boolean {
  const cx = word.x + word.w / 2;
  const cy = word.y + word.h / 2;
  return cx >= rect.x && cy >= rect.y && cx < rect.x + rect.w && cy < rect.y + rect.h;
}

/**
 * Screen-space words whose center sits in `window`, shifted into that window's
 * coordinates. A word an occluder covers is dropped.
 */
export function toWindowWords(words: Word[], window: Box, occluders: Box[]): Word[] {
  const origin = { x: window.x, y: window.y };
  const local: Word[] = [];
  for (const word of words) {
    if (!centerIn(word, window)) continue;
    local.push({ ...word, x: word.x - window.x, y: word.y - window.y });
  }
  return local.filter((word) => !coveredBy(word, origin, occluders));
}

/** Words whose screen rect is mostly inside another client's window. */
export function coveredBy(word: Word, origin: { x: number; y: number }, others: Box[]): boolean {
  const sx = origin.x + word.x;
  const sy = origin.y + word.y;
  const area = word.w * word.h;
  if (area <= 0) return false;
  for (const other of others) {
    const x = Math.max(sx, other.x);
    const y = Math.max(sy, other.y);
    const r = Math.min(sx + word.w, other.x + other.w);
    const b = Math.min(sy + word.h, other.y + other.h);
    if (r > x && b > y && ((r - x) * (b - y)) / area > 0.3) return true;
  }
  return false;
}

/** One Hyprland client the tour can mask against. The rectangle is screen `at` and `size`. */
export type GlassClient = {
  address: string;
  x: number;
  y: number;
  w: number;
  h: number;
  workspace: number;
};

/**
 * The latched viewer for one sample, plus every other client.
 * No address yet, or an address missing from the list, has no rectangle.
 */
export type ViewerGlass = {
  viewer: { x: number; y: number; w: number; h: number; workspace: number } | null;
  activeWorkspace: number;
  others: { x: number; y: number; w: number; h: number; workspace: number }[];
};

/** The client the tour latched, in the geometry the list has now. */
export function viewerGlass(
  address: string | null,
  clients: readonly GlassClient[],
  activeWorkspace: number,
): ViewerGlass {
  if (!address) return { viewer: null, activeWorkspace, others: [] };
  const row = clients.find((client) => client.address === address);
  if (!row) return { viewer: null, activeWorkspace, others: [] };
  return {
    viewer: { x: row.x, y: row.y, w: row.w, h: row.h, workspace: row.workspace },
    activeWorkspace,
    others: clients
      .filter((client) => client.address !== address)
      .map((client) => ({ x: client.x, y: client.y, w: client.w, h: client.h, workspace: client.workspace })),
  };
}

/**
 * Words of one full-output reading kept for the tour.
 * A word stays when its center sits inside the latched client. The screen box is unchanged.
 * No latched client, or a client off the active workspace, keeps nothing.
 * `coveredBy` drops a word another client on that workspace covers.
 */
export function columnsInsideViewer(
  text: readonly string[],
  x: readonly number[],
  y: readonly number[],
  w: readonly number[],
  h: readonly number[],
  mask: ViewerGlass,
): { text: string[]; x: number[]; y: number[]; w: number[]; h: number[] } {
  const empty = { text: [] as string[], x: [] as number[], y: [] as number[], w: [] as number[], h: [] as number[] };
  const viewer = mask.viewer;
  if (!viewer || viewer.workspace !== mask.activeWorkspace) return empty;
  const occluders = mask.others
    .filter((other) => other.workspace === viewer.workspace)
    .map((other) => ({ x: other.x, y: other.y, w: other.w, h: other.h }));
  const kept = { text: [] as string[], x: [] as number[], y: [] as number[], w: [] as number[], h: [] as number[] };
  const n = Math.min(text.length, x.length, y.length, w.length, h.length);
  for (let i = 0; i < n; i++) {
    if (!text[i] || !(w[i] > 0) || !(h[i] > 0)) continue;
    const word: Word = { x: x[i], y: y[i], w: w[i], h: h[i], text: text[i], conf: 1 };
    if (!centerIn(word, viewer)) continue;
    if (coveredBy(word, { x: 0, y: 0 }, occluders)) continue;
    kept.text.push(word.text);
    kept.x.push(word.x);
    kept.y.push(word.y);
    kept.w.push(word.w);
    kept.h.push(word.h);
  }
  return kept;
}
