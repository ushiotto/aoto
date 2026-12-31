// 曲の並びは、変わったときにだけ届く (src/logic/heldSongs.ts): 届かなかった並びは、画面が読み直す。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, renderApp, serve } from "./appHarness";
import { advance, forWindow } from "./appRole";
import { settled } from "./chainHarness";
import { loops } from "./clipFixtures";
import { view } from "./fixtures";
import { song } from "./samplerHarness";

vi.mock(import("../api"));

const MISSING = view({
  project: song(),
  asset_files: [{ asset: 40, file: "40.wav", state: "missing", checked: "length" }],
});

test("a sound of a song that has not come yet is not called unused, and the song is read", async () => {
  const sound = { id: 60, changed_at: 1, name: "Loop", length_beats: 4 };
  const placed = {
    start: 0,
    end: 4,
    offset: 0,
    fade_in: 0,
    fade_out: 0,
    clip: { ...sound, audio: { asset: 41, region: { start: 0, end: 9 } } },
  };
  const placedIn = { ...loops([null]), song: { at: 1, placements: [placed] } };
  const whole = { ...song(), tracks: [...song().tracks, placedIn] };
  serve(MISSING);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "使えない音声ファイル 1 件" }));
  // 曲の入った知らせは届かず、次の知らせには、番号だけが付く。
  forWindow(advance({ revision: 1, project: whole }));
  act(() => {
    external({ revision: 1 }, { op: "audio_restart" });
  });
  expect(screen.getByText(/曲を読んでいます$/u)).toBeDefined();
  await settled();
  expect(screen.queryByText(/曲を読んでいます$/u)).toBeNull();
  expect(screen.getByText(/· Loops$/u)).toBeDefined();
  await user.keyboard("{Escape}");
});
