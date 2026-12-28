import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { settle } from "../test/soundBench";
import type { FailureKind, JobId } from "../types";
import { createFoundOutline, type FoundWave } from "./foundOutline";
import type { Outcome } from "./refusal";
import type { OutsideRequest } from "./request";

const sound = (name: string) => ({ path: `/s/${name}`, seen: name });
const drawn = (at: number): Outcome => ({
  ok: true,
  view: view({
    sounds: {
      folders: [],
      index: { state: "ready", sounds: 1 },
      outline: { path: "/s", seen: "s", shape: { channels: 1, sample_rate: 48_000, frames: 1 }, points: [[-at, at]] },
    },
  }),
});
const refused = (kind: FailureKind): Outcome => ({ ok: false, refusal: { kind, message: "no" } });

function bench() {
  const asked: { path: string; begin: () => void; end: (outcome: Outcome) => Promise<void> }[] = [];
  const cancelled: JobId[] = [];
  const waves: FoundWave[] = [];
  const outline = createFoundOutline({
    send: (request: OutsideRequest, quiet, begun) =>
      new Promise((resolve) => {
        if (request.op !== "sound_outline" || !quiet) throw new Error(request.op);
        const job = `job ${request.path}`;
        asked.push({
          path: request.path,
          begin: () => {
            begun(job);
          },
          end: (outcome) => {
            resolve({ sent: true, request, outcome, dropped: 0 });
            return settle();
          },
        });
      }),
    cancel: (job) => {
      cancelled.push(job);
    },
    changed: (wave) => {
      waves.push(wave);
    },
  });
  return { outline, asked, cancelled, waves, paths: () => asked.map(({ path }) => path) };
}

test("the outline of the chosen sound is read and shown", async () => {
  const { outline, asked, waves } = bench();
  outline.want(sound("a"));
  asked[0]?.begin();
  await asked[0]?.end(drawn(5));
  expect(waves).toEqual([{ state: "asking" }, { state: "drawn", points: [[-5, 5]] }]);
});

test("while one request has not begun, only the newest sound waits, and old answers show nothing", async () => {
  const { outline, asked, waves, paths } = bench();
  for (const name of ["a", "b", "c"]) outline.want(sound(name));
  expect(paths()).toEqual(["/s/a"]);
  asked[0]?.begin();
  expect(paths()).toEqual(["/s/a", "/s/c"]);
  asked[1]?.begin();
  await asked[0]?.end(refused("replaced"));
  expect(waves.at(-1)).toEqual({ state: "asking" });
  await asked[1]?.end(drawn(3));
  expect(waves.at(-1)).toEqual({ state: "drawn", points: [[-3, 3]] });
  expect(paths()).toHaveLength(2);
});

test("a request that was refused before it began lets the newest one go", async () => {
  const { outline, asked, waves, paths } = bench();
  outline.want(sound("a"));
  outline.want(sound("b"));
  await asked[0]?.end(refused("not_answering"));
  expect(paths()).toEqual(["/s/a", "/s/b"]);
  expect(waves.at(-1)).toEqual({ state: "asking" });
});

test("what is not wanted any more is cancelled by its name, also when it begins late", async () => {
  const first = bench();
  first.outline.want(sound("a"));
  first.asked[0]?.begin();
  first.outline.want(null);
  expect(first.cancelled).toEqual(["job /s/a"]);
  const late = bench();
  late.outline.want(sound("a"));
  late.outline.want(null);
  late.asked[0]?.begin();
  expect(late.cancelled).toEqual(["job /s/a"]);
  await late.asked[0]?.end(refused("cancelled"));
  expect(late.waves).toEqual([{ state: "asking" }]);
  expect(late.paths()).toHaveLength(1);
});

test("a disk that does not answer is told, and can be tried again", async () => {
  const { outline, asked, waves, paths } = bench();
  outline.want(sound("a"));
  await asked[0]?.end(refused("not_answering"));
  expect(waves.at(-1)).toMatchObject({ state: "failed", why: { text: "ディスクが答えないので、音を読めません" } });
  outline.again();
  expect(paths()).toEqual(["/s/a", "/s/a"]);
});

test("a reading that the CLI took over is not called replaced", async () => {
  const { outline, asked, waves } = bench();
  outline.want(sound("a"));
  asked[0]?.begin();
  await asked[0]?.end(refused("replaced"));
  expect(waves.at(-1)).toMatchObject({ state: "failed", why: { text: "波形は、まだ読んでいません", lost: false } });
});
