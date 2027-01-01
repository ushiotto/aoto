import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import type { Job, Request } from "../types";
import { changedBy, NOTHING_ASIDE, working } from "./aside";

const job = (id: string, change: Partial<Job> = {}): Job => ({
  id,
  kind: "scan",
  state: "running",
  done_bytes: 0,
  ...change,
});
const START = { ...NOTHING_ASIDE, view: view({ sequence: "5" }) };

test("a job and a scan of the folders are followed next to each other", () => {
  const both = working(START, view({ sequence: "5", job: job("a.1"), scan: job("a.2") }));
  expect(both).toMatchObject({ job: { id: "a.1" }, scan: { id: "a.2" } });
  expect(working(both, view({ sequence: "4" }))).toBe(both);
  expect(working(both, view({ sequence: "6", scan: job("a.2") }))).toMatchObject({ job: null, scan: { id: "a.2" } });
  const asked = view({ sequence: "6", job: job("a.1"), scan: job("a.2", { state: "done" }) });
  expect(working(both, asked)).toMatchObject({ job: { id: "a.1" }, scan: null });
});

test("an export is followed next to the others, and is over when its own end is told", () => {
  const running = working(START, view({ sequence: "5", job: job("a.1"), export: job("a.3", { kind: "export" }) }));
  expect(running).toMatchObject({ job: { id: "a.1" }, exporting: { id: "a.3" } });
  const done = view({ sequence: "5", job: job("a.1"), export: job("a.3", { kind: "export", state: "done" }) });
  expect(working(running, done)).toMatchObject({ job: { id: "a.1" }, exporting: null });
});

test("a question is not a job that others wait for, and a job that takes its place is", () => {
  const question = job("a.1", { kind: "table_ask" });
  const asking = working(START, view({ sequence: "5", job: question }));
  expect(asking).toMatchObject({ job: null, asking: { id: "a.1" } });
  const started = job("a.2", { kind: "import" });
  expect(working(asking, view({ sequence: "6", job: started }))).toMatchObject({ job: { id: "a.2" }, asking: null });
  expect(working(asking, view({ sequence: "6" }))).toMatchObject({ job: null, asking: null });
});

const after = (request: Request) => {
  const { shelved, sounded } = changedBy(NOTHING_ASIDE, request);
  return [shelved, sounded];
};

test("what the outside changed is counted for the list that shows it", () => {
  expect(after({ op: "library_set", folder: null })).toEqual([1, 0]);
  expect(after({ op: "sound_folder_add", path: "/s" })).toEqual([0, 1]);
  expect(after({ op: "sound_folder_remove", path: "/s" })).toEqual([0, 1]);
  expect(after({ op: "sound_scan" })).toEqual([0, 1]);
  expect(after({ op: "sound_search" })).toEqual([0, 0]);
});

test("a save that takes long is followed, and is gone when the app no longer names it", () => {
  const saving = { job: "a.4", path: "/drive/song.aoto" };
  const running = working(START, view({ sequence: "5", saving }));
  expect(running.saving).toEqual(saving);
  expect(working(running, view({ sequence: "4" }))).toBe(running);
  expect(working(running, view({ sequence: "5" })).saving).toBeNull();
});
