// 見つけた音を、長さ・レート・チャンネル数で絞る欄。言葉で探すことは appSounds.test.tsx。
import { fireEvent, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, renderApp, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { press } from "./screenSteps";
import { DRUMS, indexedShelf, openSounds, shelfBecomes, sound, soundApp, soundRequests, typeWords } from "./soundScene";

vi.mock(import("../api"));

const SEARCH = { op: "sound_search", limit: 500 } as const;
const panel = () => screen.queryByRole("region", { name: "音を探す" });
const choose = async (name: string, label: string) => {
  const field = screen.getByRole("combobox", { name });
  fireEvent.change(field, {
    target: { value: within(field).getByRole<HTMLOptionElement>("option", { name: label }).value },
  });
  await settled();
};

test("the sounds are narrowed by length, rate and channels on top of the words, and all at once widened again", async () => {
  serve();
  shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav")] }));
  answering(soundApp);
  await renderApp();
  await openSounds();
  await typeWords("zzz");
  await choose("長さで絞る", "1 秒まで");
  await choose("チャンネル数で絞る", "モノラル");
  const narrowed = { ...SEARCH, words: "zzz", max_seconds: 1, channels: 1 };
  expect(soundRequests().at(-1)).toEqual(narrowed);
  expect(panel()?.textContent).toContain("0 個。長さ・レート・チャンネル数で絞っています");
  await press("絞るのをやめる");
  await settled();
  expect(soundRequests().at(-1)).toEqual({ ...SEARCH, words: "zzz" });
  expect(screen.queryByRole("button", { name: "絞るのをやめる" })).toBeNull();
  // ボタンは消える。フォーカスは、欄の中に残る。
  expect(panel()?.contains(document.activeElement)).toBe(true);
});
