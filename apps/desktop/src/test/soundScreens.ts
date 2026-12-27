// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、音を探す欄のもの。
import { answering } from "./appHarness";
import { button } from "./screenSteps";
import { DRUMS, indexedShelf, openSounds, shelfBecomes, sound, soundApp } from "./soundScene";

export const SOUND_SCREENS: Record<string, () => Promise<unknown>> = {
  "the sounds of the folders": async () => {
    shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav")] }));
    answering(soundApp);
    await openSounds();
    await button("調べ直す");
  },
  "sounds that cannot be read": async () => {
    answering({ kind: "rejected", message: "sounds.json is damaged" });
    await openSounds();
    await button("もう 1 度探す");
  },
};
