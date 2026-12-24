import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { locateStill, verifyBookLine } from "../dist/locate/surface.js";
import type { Word } from "../src/locate/core.ts";
import type { StillDeps, StillOpts } from "../src/locate/surface.ts";

const root = dirname(fileURLToPath(import.meta.url));

const client = {
  address: "0x1",
  x: 0,
  y: 0,
  w: 800,
  h: 600,
  className: "foot",
  title: "shell",
  workspace: 1,
  pid: 1,
  floating: false,
  focusHistoryID: 1,
};

function word(text: string, x: number, y: number): Word {
  return { x, y, w: 48, h: 16, text, conf: 90 };
}

const phrase = [word("alpha", 40, 100), word("beta", 100, 100)];
const book = [...phrase, word("gamma", 40, 140), word("deltaextra", 100, 140)];
const page = [
  word("alpha", 40, 100),
  word("beta", 100, 100),
  word("gamma", 160, 100),
  word("delta", 220, 100),
  word("epsilon", 280, 100),
];

function opts(verify: boolean): StillOpts {
  return {
    source: "terminal",
    query: "alpha beta",
    pad: 0,
    timeoutMs: 5_000,
    verify,
    choose: () => client,
    missedHint: "missed",
    absentHint: "absent",
  };
}

function harness(recall: Word[] | null, ocr: StillDeps["ocr"]): { deps: StillDeps; logs: string[] } {
  const logs: string[] = [];
  let now = 1_000;
  const deps: StillDeps = {
    async clients() {
      return [client];
    },
    async focused() {
      return { address: client.address, workspace: 1 };
    },
    async screen() {
      return { w: 1920, h: 1080 };
    },
    ocr,
    async sleep(ms: number) {
      now += ms;
    },
    now: () => now,
    log(line: string) {
      logs.push(line);
    },
  };
  if (recall) deps.recall = async () => recall;
  return { deps, logs };
}

function bookLines(logs: string[]): string[] {
  return logs.filter((line) => line.startsWith("[locate] verify book="));
}

test("verifyBookLine names the four crop results and no other spelling", () => {
  const agree = verifyBookLine({ ok: true });
  const next = verifyBookLine({
    ok: false,
    source: "pdf",
    error: "verify_failed",
    hint: "The tint check failed: the crop includes the next line.",
  });
  const missing = verifyBookLine({
    ok: false,
    source: "pdf",
    error: "verify_failed",
    hint: "The tint check failed: the crop does not contain the query.",
  });
  const failed = verifyBookLine({
    ok: false,
    source: "pdf",
    error: "ocr_failed",
    hint: "tesseract exited 1",
  });
  const odd = verifyBookLine({
    ok: false,
    source: "pdf",
    error: "verify_failed",
    hint: "the crop was the wrong size",
  });
  assert.equal(agree, "[locate] verify book=1 result=agree");
  assert.equal(next, "[locate] verify book=1 result=next_line");
  assert.equal(missing, "[locate] verify book=1 result=missing");
  assert.equal(failed, "[locate] verify book=1 result=ocr_failed");
  assert.equal(odd, "[locate] verify book=1 result=ocr_failed");
  for (const line of [agree, next, missing, failed, odd]) {
    assert.match(line, /^\[locate\] verify book=1 result=(agree|next_line|missing|ocr_failed)$/);
  }
});

test("a book hit logs the line and then takes the existing branch", async () => {
  const agree = harness(book, async (rect) => {
    assert.ok(rect.w < client.w);
    return phrase;
  });
  const agreed = await locateStill(opts(true), agree.deps);
  assert.equal(agreed.ok, true);
  if (agreed.ok) assert.equal(agreed.method, "screen-text-memory");
  assert.deepEqual(bookLines(agree.logs), ["[locate] verify book=1 result=agree"]);

  let nextShots = 0;
  const next = harness(book, async () => {
    nextShots += 1;
    return [...phrase, word("deltaextra", 100, 140)];
  });
  const tinted = await locateStill(opts(true), next.deps);
  assert.equal(tinted.ok, true);
  if (tinted.ok) assert.equal(tinted.method, "screen-text-memory");
  assert.equal(nextShots, 1);
  assert.deepEqual(bookLines(next.logs), ["[locate] verify book=1 result=next_line"]);
  assert.equal(
    next.logs.some((line) => line.includes("highlighting the matched text")),
    true,
  );

  let crops = 0;
  const missed = harness(book, async (rect) => {
    if (rect.w === client.w && rect.h === client.h) return page;
    crops += 1;
    if (crops === 1) return [word("unrelated", 40, 100)];
    return phrase;
  });
  const reread = await locateStill(opts(true), missed.deps);
  assert.equal(reread.ok, true);
  if (reread.ok) assert.equal(reread.method, "hypr-focused-ocr");
  assert.deepEqual(bookLines(missed.logs), ["[locate] verify book=1 result=missing"]);
  assert.equal(
    missed.logs.some((line) => line.includes("memory crop failed; reading the window")),
    true,
  );

  let failedShots = 0;
  const failed = harness(book, async () => {
    failedShots += 1;
    throw new Error("crop down");
  });
  const dropped = await locateStill(opts(true), failed.deps);
  assert.equal(dropped.ok, false);
  if (!dropped.ok) assert.equal(dropped.error, "ocr_failed");
  assert.ok(failedShots >= 2);
  assert.deepEqual(bookLines(failed.logs), ["[locate] verify book=1 result=ocr_failed"]);
  assert.equal(
    failed.logs.some((line) => line.includes("memory crop failed; reading the window")),
    true,
  );
});

test("verify off and a window read write no book line", async () => {
  let shots = 0;
  const quiet = harness(book, async () => {
    shots += 1;
    return phrase;
  });
  const held = await locateStill(opts(false), quiet.deps);
  assert.equal(held.ok, true);
  if (held.ok) assert.equal(held.method, "screen-text-memory");
  assert.equal(shots, 0);
  assert.deepEqual(bookLines(quiet.logs), []);

  const window = harness(null, async (rect) => {
    if (rect.w === client.w && rect.h === client.h) return page;
    return phrase;
  });
  const read = await locateStill(opts(true), window.deps);
  assert.equal(read.ok, true);
  if (read.ok) assert.equal(read.method, "hypr-focused-ocr");
  assert.deepEqual(bookLines(window.logs), []);

  const thrown = harness(null, async (rect) => {
    if (rect.w === client.w && rect.h === client.h) return page;
    throw new Error("crop down");
  });
  const crop = await locateStill(opts(true), thrown.deps);
  assert.equal(crop.ok, false);
  if (!crop.ok) assert.equal(crop.error, "ocr_failed");
  assert.deepEqual(bookLines(thrown.logs), []);

  const web = readFileSync(join(root, "../src/locate/web.ts"), "utf8");
  assert.equal(web.includes("verifyBookLine"), false);
  assert.equal(web.includes("[locate] verify book="), false);
});

test("the book line sits after both window reads and names neither psm 3 nor dpi", () => {
  const surface = readFileSync(join(root, "../src/locate/surface.ts"), "utf8");
  const fn = surface.slice(surface.indexOf("export function verifyBookLine"), surface.indexOf("function sameWindow"));
  const body = surface.slice(surface.indexOf("export async function locateStill"));
  const retryAt = body.indexOf(', "3")');
  const callAt = body.indexOf("verifyBookLine(");
  assert.ok(fn.length > 0);
  assert.ok(retryAt > 0);
  assert.ok(callAt > retryAt);
  assert.equal(fn.includes('"3"'), false);
  assert.equal(fn.includes("--dpi"), false);
  assert.equal(body.slice(callAt, callAt + "verifyBookLine(checked)".length).includes('"3"'), false);
  assert.equal(body.slice(callAt, callAt + "verifyBookLine(checked)".length).includes("--dpi"), false);
});

test("verify_book.py prints the counts named in the fixture", () => {
  const fixturePath = join(root, "fixtures/verify_book.log");
  const fixture = readFileSync(fixturePath, "utf8");
  const expected = fixture.split("\n")[0].replace(/^#\s*/, "");
  const run = spawnSync("python3", [join(root, "../scripts/verify_book.py")], {
    input: fixture,
    encoding: "utf8",
  });
  assert.equal(run.status, 0);
  assert.equal(run.stdout, `${expected}\n`);
});
