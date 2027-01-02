// トラックの LFO の段: 揺れを、トラックで 1 つにするか、ノートごとにするか。
import { fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, renderApp, requests, serve } from "./appHarness";
import { chainApp, settled } from "./chainHarness";
import { view } from "./fixtures";
import { lfo, lfoSong } from "./lfoFixtures";
import { openStrip } from "./lfoScreens";

vi.mock(import("../api"));

const choice = (name: string) => screen.getByRole<HTMLSelectElement>("combobox", { name });

test("how an LFO sways is chosen in its row, and refused with the reason while a target stands in the way", async () => {
  serve(view({ project: lfoSong([lfo(), lfo({ id: 32, start: "note", targets: [] })]) }));
  answering(chainApp);
  await renderApp();
  await openStrip();
  const stuck = choice("LFO 1 の揺れ方");
  expect(stuck.disabled).toBe(true);
  expect(stuck.title).toContain("ノートごとには揺らせない");
  const free = choice("LFO 2 の揺れ方");
  expect([free.disabled, free.value]).toEqual([false, "note"]);
  // いまの音源 (ベース) には、ノートごとに揺らせる値がない。
  expect(choice("LFO 2 の先を選ぶ").disabled).toBe(true);
  fireEvent.change(free, { target: { value: "track" } });
  await settled();
  expect(requests()).toMatchObject([
    { op: "dispatch", command: { type: "lfo_set_start", track: { id: 10 }, lfo: { id: 32 }, start: "track" } },
  ]);
});
