// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、音を探す欄とドラムのパッドのもの。
import { fireEvent, screen } from "@testing-library/react";
import { answering } from "./appHarness";
import { settled } from "./chainHarness";
import { foundApp, foundBut } from "./foundScene";
import type { Answering } from "./appRole";
import { PAD_SCREENS } from "./padScreens";
import { button } from "./screenSteps";
import { DRUMS, indexedShelf, openSounds, shelfBecomes, sound, soundApp } from "./soundScene";

/** 見つけた音を 1 つ選んだところ。 */
async function choose(answers: Answering) {
  shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav")] }));
  answering(answers);
  await openSounds();
  fireEvent.click(screen.getByRole("option", { name: /Kick/u }));
  await settled();
}

export const SOUND_SCREENS: Record<string, () => Promise<unknown>> = {
  ...PAD_SCREENS,
  "the sounds of the folders": async () => {
    shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav")] }));
    answering(soundApp);
    await openSounds();
    await button("調べ直す");
  },
  "a found sound": async () => {
    await choose(foundApp);
    await button("取り込むだけ");
  },
  "a found sound whose wave cannot be read": async () => {
    await choose(foundBut("sound_outline", { kind: "not_answering", message: "no answer" }));
    await button("もう 1 度");
  },
  "sounds that cannot be read": async () => {
    answering({ kind: "rejected", message: "sounds.json is damaged" });
    await openSounds();
    await button("もう 1 度探す");
  },
};
