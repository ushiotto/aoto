// フェードのあるクリップは切れない: 断られる前に、どの値を外せばよいかを言う。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { changed, song } from "./clipHarness";
import { click, cutButton, HITS, lines, openSlices, said, slicesSent } from "./sliceScene";

vi.mock(import("../api"));

const hits = () => screen.getByRole<HTMLButtonElement>("button", { name: "打音" });

test("a clip with fades says which to take off, asks for nothing, and can be ruled once they are gone", async () => {
  await openSlices({ project: song({ fade_in_ms: 200, fade_out_ms: 5 }) });
  expect(said()).toBe("フェードのあるクリップは切れません。Fade In と Fade Out を 0 ms にしてください");
  expect([hits().disabled, cutButton().disabled, slicesSent()]).toEqual([true, true, []]);
  changed(1, { project: song() });
  expect(said()).toBe("打音か拍ごとで、切れ目を引く");
  await click("打音");
  expect(lines()).toEqual([0, ...HITS]);
  expect(cutButton().disabled).toBe(false);
});

test("a fade put on after the lines were drawn only holds the cut back", async () => {
  await openSlices();
  changed(1, { project: song({ fade_out_ms: 5 }) });
  expect(said()).toContain("Fade Out を 0 ms に");
  expect([lines(), cutButton().disabled]).toEqual([[0, ...HITS], true]);
  changed(2, { project: song() });
  expect([screen.queryByRole("alert"), cutButton().disabled]).toEqual([null, false]);
});
