import assert from "node:assert/strict";
import test from "node:test";
import {
  documentRows,
  followScroll,
  glassDeclareLine,
  glassMarks,
  lociFromProject,
  lociOnDocument,
  onPage,
  keepHeld,
  linesFromColumns,
  settleBox,
  settleLine,
  settleRule,
  uvPixels,
  type GlassLocus,
} from "../src/locate/core.ts";
import { noteOwnedScroll, releaseScroll, resetScrollHold, scrollDrifted } from "../src/locate/scrollHold.ts";
import type { Line } from "../src/locate/core.ts";

function line(y: number, text: string): Line {
  return {
    words: text.split(" ").map((word, i) => ({ x: 20 + i * 50, y, w: 40, h: 18, text: word, conf: 90 })),
  };
}

const screen = { w: 1000, h: 1000 };

test("two skips and one accept stay, and a quote that is absent does not", () => {
  const lines = [line(200, "alpha one stays"), line(400, "beta two stays"), line(600, "gamma three stays"), line(800, "delta four stays")];
  const loci: GlassLocus[] = [
    { phraseId: "lc-a", opening: "alpha one", hand: "skip", current: true },
    { phraseId: "lc-b", opening: "beta two", hand: "skip", current: false },
    { phraseId: "lc-c", opening: "gamma three", hand: "accept", current: false },
    { phraseId: "lc-d", opening: "delta four", hand: "deny", current: false },
    { phraseId: "lc-e", opening: "not on the glass", hand: "skip", current: false },
  ];
  const marks = glassMarks(loci, lines, screen);
  assert.deepEqual(
    marks.map((mark) => [mark.phraseId, mark.color]),
    [
      ["lc-a", "yellow"],
      ["lc-b", "yellow"],
      ["lc-c", "green"],
      ["lc-d", "red"],
    ],
  );
  assert.equal(marks.some((mark) => mark.phraseId === "lc-e"), false);
  assert.ok(marks[0].v > 0.1 && marks[0].v < 0.3);
});

test("onPage keeps the pdf page that is open and every locus of a web source", () => {
  const loci = [
    { phraseId: "lc-a", page: 2 },
    { phraseId: "lc-b", page: 3 },
    { phraseId: "lc-c", page: null },
  ];
  assert.deepEqual(
    onPage(loci, { kind: "pdf", page: 2 }).map((locus) => locus.phraseId),
    ["lc-a"],
  );
  assert.deepEqual(
    onPage(loci, { kind: "web" }).map((locus) => locus.phraseId),
    ["lc-a", "lc-b", "lc-c"],
  );
});

test("a locus the register has not entered is skip", () => {
  const rows = lociFromProject({
    loci: [
      { locusId: "lc-a", sourceId: "sr-1", words: "alpha one", page: "2" },
      { locusId: "lc-b", sourceId: "sr-1", words: "beta two" },
    ],
    register: { accept: [{ phraseId: "lc-a" }], skip: [], deny: [] },
  });
  assert.equal(rows[0].hand, "accept");
  assert.equal(rows[0].page, 2);
  assert.equal(rows[0].opening, "alpha one");
  assert.equal(rows[1].hand, "skip");
  assert.equal(rows[1].page, null);
});

test("an ambiguous find is a miss", () => {
  const marks = glassMarks(
    [{ phraseId: "lc-a", opening: "alpha one", hand: "skip", current: true }],
    [line(200, "alpha one stays"), line(400, "alpha one again")],
    screen,
  );
  assert.deepEqual(marks, []);
});

test("a held locus that has left the message is absent", () => {
  const marks = glassMarks(
    [{ phraseId: "lc-a", opening: "alpha one", hand: "accept", current: true }],
    [line(200, "other words here")],
    screen,
  );
  assert.deepEqual(marks, []);
});

test("a shared bottom does not grow upward, and a repeated lower top replaces the bar", () => {
  const panel = { w: 1920, h: 1080 };
  const tall = { u: 0.511, v: 0.685, w: 0.469, h: 0.105 };
  const short = { u: 0.511, v: 0.756, w: 0.469, h: 0.033 };
  const shortLine = { u: 0.511, v: 0.756, w: 0.469, h: 0.034 };
  assert.equal(settleRule(short, tall, panel).name, "top");
  assert.deepEqual(settleBox(short, tall, panel), short);
  assert.equal(settleRule(shortLine, tall, panel).name, "top");
  assert.deepEqual(settleBox(shortLine, tall, panel), shortLine);
  assert.equal(settleRule(tall, short, panel).name, "top");
  assert.deepEqual(settleBox(tall, short, panel), tall);
  assert.equal(settleRule(tall, shortLine, panel).name, "top");
  assert.deepEqual(settleBox(tall, shortLine, panel), tall);
  assert.equal(settleRule(tall, short, panel, short).name, "line");
  assert.deepEqual(settleBox(tall, short, panel, short), short);
  const inside = { u: 0.55, v: 0.7, w: 0.2, h: 0.03 };
  assert.equal(settleRule(tall, inside, panel).name, "end");
  assert.deepEqual(settleBox(tall, inside, panel), tall);
  const shown = { u: 0.5, v: 0.8, w: 0.4, h: 0.03 };
  const measured = { u: 0.5, v: 0.7, w: 0.4, h: 0.09 };
  assert.equal(settleRule(shown, measured, panel).name, "jump");
  assert.deepEqual(settleBox(shown, measured, panel), measured);
});

test("a move inside a tenth tracks, and a bottom past one line still unions", () => {
  const shown = { u: 0.2, v: 0.4, w: 0.4, h: 0.2 };
  const measured = {
    u: shown.u + shown.w * 0.1,
    v: shown.v + shown.h * 0.1,
    w: shown.w - shown.w * 0.1,
    h: shown.h - shown.h * 0.1,
  };
  assert.deepEqual(settleBox(shown, measured), measured);
  const low = { u: 0.5, v: 0.5, w: 0.2, h: 0.1 };
  const shifted = { u: 0.5, v: 0.52, w: 0.2, h: 0.1 };
  assert.equal(settleRule(low, shifted).name, "top");
  assert.deepEqual(settleBox(low, shifted), low);
  assert.equal(settleRule(low, shifted, { w: 1920, h: 1080 }, shifted).name, "line");
  assert.deepEqual(settleBox(low, shifted, { w: 1920, h: 1080 }, shifted), shifted);
  const base = { u: 0, v: 0, w: 0.5, h: 0.25 };
  const atJump = { u: 0, v: 0.2, w: 0.5, h: 0.25 };
  const held = settleBox(base, atJump);
  assert.equal(held.v, 0);
  assert.ok(Math.abs(held.h - 0.45) < 1e-12);
  const jumped = { u: 0, v: 0.1, w: 0.5, h: 0.4 };
  assert.equal(settleRule(base, jumped).name, "jump");
  assert.deepEqual(settleBox(base, jumped), jumped);
});

function px(x: number, y: number, w: number, h: number, screen = { w: 1920, h: 1080 }) {
  return { u: x / screen.w, v: y / screen.h, w: w / screen.w, h: h / screen.h };
}

test("the same lines do not grow wider, and a jump to the chat width keeps the column", () => {
  const panel = { w: 1920, h: 1080 };
  const column = px(982, 300, 900, 40, panel);
  const wider = px(400, 300, 1400, 40, panel);
  assert.equal(settleRule(column, wider, panel).name, "wide");
  assert.deepEqual(settleBox(column, wider, panel), column);
  assert.equal(settleRule(column, wider, panel, wider).name, "wide");
  const slim = px(1082, 300, 500, 40, panel);
  assert.equal(settleRule(column, slim, panel).name, "column");
  assert.deepEqual(settleBox(column, slim, panel), column);
  assert.equal(settleRule(column, slim, panel, slim).name, "narrow");
  assert.deepEqual(settleBox(column, slim, panel, slim), slim);
  const sentence = px(982, 319, 900, 38, panel);
  const chat = px(46, 257, 1836, 100, panel);
  assert.equal(settleRule(sentence, chat, panel).name, "wide");
  assert.deepEqual(settleBox(sentence, chat, panel), sentence);
  assert.equal(settleRule(sentence, chat, panel, chat).name, "wide");
  assert.deepEqual(settleBox(sentence, chat, panel, chat), sentence);
});

test("a reading keeps every phrase it sees", () => {
  const seen = ["a", "b", "c", "d"].map((id, i) => ({
    phraseId: id,
    color: "yellow" as const,
    u: 0.1,
    v: 0.1 * (i + 1),
    w: 0.1,
    h: 0.04,
  }));
  assert.deepEqual(
    keepHeld([], seen).map((mark) => mark.phraseId),
    ["a", "b", "c", "d"],
  );
});

test("a miss leaves a placed mark and a hit moves it", () => {
  const placed = { phraseId: "lc-a", box: { u: 0.2, v: 0.3, w: 0.1, h: 0.04 } };
  const missed = keepHeld([placed], []);
  assert.deepEqual(missed, [placed]);
  const moved = keepHeld([placed], [{ phraseId: "lc-a", color: "yellow", u: 0.4, v: 0.5, w: 0.1, h: 0.04 }]);
  assert.equal(moved[0].box.v, 0.5);
  const added = keepHeld([placed], [{ phraseId: "lc-b", color: "green", u: 0.1, v: 0.2, w: 0.1, h: 0.04 }]);
  assert.deepEqual(added.map((mark) => mark.phraseId), ["lc-a", "lc-b"]);
});

test("a scroll into the outer band drops the mark", () => {
  const inside = followScroll({ u: 0.1, v: 0.4, w: 0.2, h: 0.04 }, 0, 1000);
  assert.equal(inside, inside);
  const shifted = followScroll({ u: 0.1, v: 0.4, w: 0.2, h: 0.04 }, 100, 1000);
  assert.notEqual(shifted, "drop");
  if (shifted !== "drop") assert.ok(Math.abs(shifted.v - 0.3) < 1e-9);
  assert.equal(followScroll({ u: 0.1, v: 0.08, w: 0.2, h: 0.04 }, 40, 1000), "drop");
});

test("screen-text columns become lines", () => {
  const lines = linesFromColumns(["alpha", "one"], [20, 70], [200, 200], [40, 40], [18, 18]);
  assert.equal(lines.length, 1);
  assert.equal(lines[0].words.map((word) => word.text).join(" "), "alpha one");
});

test("a declared glass box logs the query and the union", () => {
  const lines = [line(200, "alpha one stays")];
  const seen: string[] = [];
  const prior = console.error;
  console.error = ((line?: unknown) => {
    seen.push(String(line));
  }) as typeof console.error;
  try {
    glassMarks([{ phraseId: "lc-a", opening: "alpha one", hand: "skip", current: true }], lines, screen);
  } finally {
    console.error = prior;
  }
  assert.deepEqual(seen, [
    '[glass] lc-a "alpha one" lines "alpha one" .. "alpha one" union 90x18 at 20,200',
  ]);
  assert.equal(
    glassDeclareLine("lc-1", 'known as "the effect"', "Inductive effect", "known as the inductive effect.", {
      x: 982,
      y: 740,
      w: 900,
      h: 113,
    }),
    '[glass] lc-1 "known as \'the effect\'" lines "Inductive effect" .. "known as the inductive effect." union 900x113 at 982,740',
  );
});

test("the settle log names the rule and the scroll beside the widths", () => {
  const panel = { w: 1920, h: 1080 };
  const tall = { u: 0.511, v: 0.685, w: 0.469, h: 0.105 };
  const short = { u: 0.511, v: 0.756, w: 0.469, h: 0.033 };
  assert.equal(settleRule(short, tall, panel).name, "top");
  assert.deepEqual(settleRule(tall, short, panel).box, tall);
  assert.equal(settleRule(tall, short, panel, short).name, "line");
  const shown = { u: 0.2, v: 0.4, w: 0.4, h: 0.2 };
  const measured = {
    u: shown.u + shown.w * 0.1,
    v: shown.v + shown.h * 0.1,
    w: shown.w - shown.w * 0.1,
    h: shown.h - shown.h * 0.1,
  };
  assert.equal(settleRule(shown, measured, panel).name, "track");
  const base = { u: 0, v: 0, w: 0.5, h: 0.25 };
  const jumped = { u: 0, v: 0.1, w: 0.5, h: 0.4 };
  assert.equal(settleRule(base, jumped, panel).name, "jump");
  assert.equal(
    settleLine("union", uvPixels(tall, panel.w, panel.h), uvPixels(short, panel.w, panel.h), 569),
    "[glass] settle union shown 900x113 at 981,740 measured 900x36 at 981,816 scroll 569",
  );
  assert.equal(
    settleLine("wide", uvPixels(tall, panel.w, panel.h), uvPixels(short, panel.w, panel.h), null),
    "[glass] settle wide shown 900x113 at 981,740 measured 900x36 at 981,816 scroll ?",
  );
});

test("an open row keeps the box it opened on", () => {
  const shown = { u: 0.2, v: 0.3, w: 0.2, h: 0.04 };
  const jumped = { u: 0.6, v: 0.7, w: 0.3, h: 0.08 };
  const ruled = settleRule(shown, jumped, { w: 1920, h: 1080 }, null, true);
  assert.equal(ruled.name, "hold");
  assert.deepEqual(ruled.box, shown);
  const held = keepHeld(
    [
      { phraseId: "lc-a", box: shown },
      { phraseId: "lc-b", box: shown },
    ],
    [
      { phraseId: "lc-a", u: jumped.u, v: jumped.v, w: jumped.w, h: jumped.h },
      { phraseId: "lc-b", u: 0.1, v: 0.1, w: 0.1, h: 0.02 },
    ],
    new Set(["lc-a"]),
  );
  assert.deepEqual(held.find((mark) => mark.phraseId === "lc-a")?.box, shown);
  assert.deepEqual(held.find((mark) => mark.phraseId === "lc-b")?.box, { u: 0.1, v: 0.1, w: 0.1, h: 0.02 });
  const later = settleRule(
    shown,
    { u: shown.u, v: shown.v + 0.2, w: shown.w, h: shown.h * 2 },
    { w: 1920, h: 1080 },
    null,
    false,
  );
  assert.equal(later.name, "jump");
});

test("a scroll the driver did not issue is a drift", () => {
  resetScrollHold();
  assert.equal(scrollDrifted(10), false);
  assert.equal(scrollDrifted(12), false);
  assert.equal(scrollDrifted(20), true);
  noteOwnedScroll(20);
  assert.equal(scrollDrifted(21), false);
  resetScrollHold();
});

test("the next document's offset is not the page that was left", () => {
  resetScrollHold();
  assert.equal(scrollDrifted(400), false);
  noteOwnedScroll(400);
  releaseScroll();
  assert.equal(scrollDrifted(12), false);
  assert.equal(scrollDrifted(14), false);
  assert.equal(scrollDrifted(40), true);
  resetScrollHold();
});

const HOLLOW = "https://allpoetry.com/The-Hollow-Men";
const WASTE = "https://allpoetry.com/The-Waste-Land";

function hollowBook(register?: { accept?: { phraseId: string }[] }) {
  const sources = [
    { sourceId: "sr-1", reference: HOLLOW },
    { sourceId: "sr-2", reference: HOLLOW },
    { sourceId: "sr-3", reference: HOLLOW },
    { sourceId: "sr-5", reference: WASTE },
  ];
  const loci = lociFromProject({
    loci: [
      { locusId: "lc-hollow", sourceId: "sr-1", words: "We are the hollow men" },
      { locusId: "lc-eyes", sourceId: "sr-2", words: "With direct eyes, to death's other Kingdom" },
      { locusId: "lc-dead", sourceId: "sr-3", words: "This is the dead land" },
      { locusId: "lc-waste", sourceId: "sr-5", words: "April is the cruellest month" },
    ],
    register,
  });
  return { sources, loci };
}

test("lociOnDocument keeps every row of the open address", () => {
  const sources = [
    { sourceId: "sr-1", reference: HOLLOW, kind: "web" },
    { sourceId: "sr-2", reference: HOLLOW, kind: "file" },
    { sourceId: "sr-3", reference: HOLLOW },
    { sourceId: "sr-5", reference: WASTE },
  ];
  const loci = [
    { phraseId: "lc-hollow", sourceId: "sr-1" },
    { phraseId: "lc-eyes", sourceId: "sr-2" },
    { phraseId: "lc-dead", sourceId: "sr-3" },
    { phraseId: "lc-waste", sourceId: "sr-5" },
  ];
  const opened = lociOnDocument(loci, sources, "sr-1");
  assert.deepEqual(
    opened.map((locus) => locus.phraseId),
    ["lc-hollow", "lc-eyes", "lc-dead"],
  );
  assert.equal(opened.some((locus) => locus.sourceId !== "sr-1"), true);
  assert.deepEqual(
    lociOnDocument(loci, sources, "sr-5").map((locus) => locus.phraseId),
    ["lc-waste"],
  );
  const slashed = [
    ...loci,
    { phraseId: "lc-slash", sourceId: "sr-9" },
    { phraseId: "lc-hash", sourceId: "sr-8" },
  ];
  const addresses = [
    ...sources,
    { sourceId: "sr-9", reference: `${HOLLOW}/` },
    { sourceId: "sr-8", reference: `${HOLLOW}#song` },
  ];
  assert.deepEqual(
    lociOnDocument(slashed, addresses, "sr-1").map((locus) => locus.phraseId),
    ["lc-hollow", "lc-eyes", "lc-dead"],
  );
});

test("a missing source list keeps the open row", () => {
  const loci = [
    { phraseId: "lc-hollow", sourceId: "sr-1" },
    { phraseId: "lc-eyes", sourceId: "sr-2" },
  ];
  assert.deepEqual(
    documentRows(loci, null, "sr-1").map((locus) => locus.phraseId),
    ["lc-hollow"],
  );
  assert.deepEqual(documentRows(loci, [], "sr-1"), []);
  assert.deepEqual(
    documentRows(loci, null, null).map((locus) => locus.phraseId),
    ["lc-hollow", "lc-eyes"],
  );
});

test("onPage still cuts a PDF after the document join", () => {
  const file = "/tmp/papers/hollow.pdf";
  const other = "/tmp/papers/waste.pdf";
  const sources = [
    { sourceId: "sr-1", reference: file },
    { sourceId: "sr-2", reference: file },
    { sourceId: "sr-3", reference: other },
  ];
  const loci = [
    { phraseId: "page-1", sourceId: "sr-1", page: 1 as number | null },
    { phraseId: "page-2", sourceId: "sr-2", page: 2 },
    { phraseId: "other", sourceId: "sr-3", page: 1 },
    { phraseId: "unpaged", sourceId: "sr-1", page: null },
  ];
  const joined = lociOnDocument(loci, sources, "sr-1");
  assert.deepEqual(
    onPage(joined, { kind: "pdf", page: 1 }).map((locus) => locus.phraseId),
    ["page-1"],
  );
  assert.deepEqual(
    onPage(loci, { kind: "web" }).map((locus) => locus.phraseId),
    ["page-1", "page-2", "other", "unpaged"],
  );
});

test("a one-row document still paints every found locus", () => {
  const reference = "https://example.com/one";
  const sources = [{ sourceId: "sr-1", reference }];
  const loci = ["alpha one", "beta two", "gamma three", "delta four", "not on the glass"].map((opening, index) => ({
    phraseId: `lc-${index}`,
    sourceId: "sr-1",
    opening,
  }));
  const onDoc = lociOnDocument(loci, sources, "sr-1");
  assert.equal(onDoc.length, 5);
  const lines = [line(200, "alpha one stays"), line(400, "beta two stays"), line(600, "gamma three stays"), line(800, "delta four stays")];
  const marks = glassMarks(
    onDoc.map((locus, index) => ({
      phraseId: locus.phraseId,
      opening: locus.opening,
      hand: "skip" as const,
      current: index === 0,
    })),
    lines,
    screen,
  );
  assert.deepEqual(
    marks.map((mark) => mark.phraseId),
    ["lc-0", "lc-1", "lc-2", "lc-3"],
  );
});

function hollowLines(): Line[] {
  return [line(220, "We are the hollow men"), line(420, "With direct eyes, to death's other Kingdom")];
}

function glassOf(register?: { accept?: { phraseId: string }[] }): GlassLocus[] {
  const { sources, loci } = hollowBook(register);
  return lociOnDocument(loci, sources, "sr-1").map((locus) => ({
    phraseId: locus.phraseId,
    opening: locus.opening,
    hand: locus.hand,
    current: locus.phraseId === "lc-hollow",
  }));
}

test("the Hollow Men opening paints the lines the reading contains", () => {
  const glass = glassOf();
  assert.deepEqual(
    glass.filter((locus) => locus.current).map((locus) => locus.phraseId),
    ["lc-hollow"],
  );
  const marks = glassMarks(glass, hollowLines(), screen);
  assert.deepEqual(
    marks.map((mark) => [mark.phraseId, mark.color]),
    [
      ["lc-hollow", "yellow"],
      ["lc-eyes", "yellow"],
    ],
  );
  assert.equal(marks.some((mark) => mark.phraseId === "lc-dead"), false);
});

test("a stored hand on another row keeps its color", () => {
  const glass = glassOf({ accept: [{ phraseId: "lc-eyes" }] });
  assert.deepEqual(
    glass.filter((locus) => locus.current).map((locus) => locus.phraseId),
    ["lc-hollow"],
  );
  assert.equal(glass.find((locus) => locus.phraseId === "lc-eyes")?.hand, "accept");
  const marks = glassMarks(glass, hollowLines(), screen);
  assert.deepEqual(
    marks.map((mark) => [mark.phraseId, mark.color]),
    [
      ["lc-hollow", "yellow"],
      ["lc-eyes", "green"],
    ],
  );
});

const wide = { w: 1920, h: 1080 };

function columns(words: { text: string; x: number; y: number; w: number; h: number }[]): Line[] {
  return linesFromColumns(
    words.map((word) => word.text),
    words.map((word) => word.x),
    words.map((word) => word.y),
    words.map((word) => word.w),
    words.map((word) => word.h),
  );
}

test("the glass bar is the verse beside a wider sidebar", () => {
  const y = 567;
  const h = 12;
  const verse = ["This", "is", "the", "dead", "land"].map((text, i) => ({
    text,
    x: 1083 + i * 48,
    y,
    w: 40,
    h,
  }));
  const verseRight = verse[4].x + verse[4].w;
  const sidebar = { text: "Awyns", x: verseRight + 90, y, w: 220, h };
  assert.ok(sidebar.w > verse.reduce((sum, word) => sum + word.w, 0));
  const seen: string[] = [];
  const prior = console.error;
  console.error = ((line?: unknown) => {
    seen.push(String(line));
  }) as typeof console.error;
  let marks: ReturnType<typeof glassMarks> = [];
  try {
    marks = glassMarks(
      [{ phraseId: "lc-dead", opening: "This is the dead land", hand: "skip", current: true }],
      columns([...verse, sidebar]),
      wide,
    );
  } finally {
    console.error = prior;
  }
  assert.equal(marks.length, 1);
  assert.equal(marks[0].u, 1083 / wide.w);
  assert.equal(marks[0].v, y / wide.h);
  assert.equal(marks[0].w, (verseRight - 1083) / wide.w);
  assert.equal(marks[0].h, h / wide.h);
  assert.ok(sidebar.x >= marks[0].u * wide.w + marks[0].w * wide.w);
  assert.equal(seen.length, 1);
  assert.match(seen[0], /This is the dead land/);
  assert.equal(seen[0].includes(sidebar.text), false);
});

test("a gap of 79 stays in the phrase", () => {
  const y = 400;
  const h = 14;
  const heads = ["This", "is", "the", "dead"].map((text, i) => ({ text, x: 100 + i * 50, y, w: 40, h }));
  const dead = heads[3];
  const land = { text: "land", x: dead.x + dead.w + 79, y, w: 36, h };
  const marks = glassMarks(
    [{ phraseId: "lc-dead", opening: "This is the dead land", hand: "skip", current: true }],
    columns([...heads, land]),
    wide,
  );
  assert.equal(marks.length, 1);
  assert.equal(marks[0].u, 100 / wide.w);
  assert.equal(marks[0].v, y / wide.h);
  assert.equal(marks[0].w, (land.x + land.w - 100) / wide.w);
  assert.equal(marks[0].h, h / wide.h);
});
