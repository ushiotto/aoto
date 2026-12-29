// 窓を閉じる手順 (src/logic/close.ts) が、録っている演奏を先に曲に並べること (#51)。
import { expect, test } from "vitest";
import { closeScene as scene, tick } from "../test/closeHarness";
import { view } from "../test/fixtures";

const CLEAN = view({ path: "/music/song.aoto" });

test("a performance is laid before the question, which is about the document with it", async () => {
  const { closer, sent, last, lay } = scene(CLEAN);
  const laid = { ...CLEAN, dirty: true, revision: CLEAN.revision + 1 };
  lay.mockResolvedValue({ view: laid, problem: null });
  closer.request();
  await tick();
  expect(lay).toHaveBeenCalledExactlyOnceWith(CLEAN);
  expect(last()).toMatchObject({ phase: "confirm", dirty: true });
  closer.choose("discard");
  await tick();
  expect(sent).toEqual([
    { op: "quit", discard: true, expected_document: laid.document, expected_revision: laid.revision },
  ]);
});

test("a performance that could not be laid is told before anything is closed, even with nothing to save", async () => {
  const { closer, sent, last, lay } = scene(CLEAN);
  lay.mockResolvedValue({ view: CLEAN, problem: "the song is full" });
  closer.request();
  await tick();
  expect(last()).toMatchObject({ phase: "confirm", dirty: false });
  expect(JSON.stringify(last())).toContain("the song is full");
  expect(sent).toEqual([]);
});
