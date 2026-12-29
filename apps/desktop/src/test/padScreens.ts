// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、ドラムのパッドのもの。
import { act, fireEvent, screen } from "@testing-library/react";
import { answering, external } from "./appHarness";
import { settled } from "./chainHarness";
import { project } from "./fixtures";
import { foundApp } from "./foundScene";
import { drumTrack, padOn } from "./padFixture";
import { asset } from "./samplerFixture";
import { loaded } from "./samplerHarness";
import { button, press } from "./screenSteps";
import { DRUMS, indexedShelf, openSounds, shelfBecomes, sound } from "./soundScene";

const KIT = [
  padOn(601, 36, 40, { name: "Soft", high: 64 }),
  padOn(602, 36, 40, { name: "Hard", low: 65 }),
  padOn(603, 60, null, { name: "Far" }),
];
const tellKit = () => {
  act(() => {
    const drums = project({ tracks: [drumTrack(KIT)], assets: [asset(40, "kick.wav")] });
    external({ project: drums, samples: [loaded(40)] }, { op: "show" });
  });
};

export const PAD_SCREENS: Record<string, () => Promise<unknown>> = {
  "the pads of a drum track": async () => {
    tellKit();
    await press("Drums のデバイスチェーン");
    await press("音を選ぶ…");
    await button("強さ 65–127");
  },
  "a cell with no pad": async () => {
    tellKit();
    await press("Drums のデバイスチェーン");
    fireEvent.click(screen.getByRole("option", { name: "C#1 空" }));
    await button("＋ C#1 にパッドを足す");
  },
  "a found sound beside the pads": async () => {
    shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav")] }));
    answering(foundApp);
    tellKit();
    act(() => {
      screen.getByRole("main").focus();
    });
    fireEvent.keyDown(screen.getByRole("main"), { key: "ArrowRight" });
    await openSounds();
    fireEvent.click(screen.getByRole("option", { name: /Kick/u }));
    await settled();
    await button("Drums › C1 Soft");
  },
};
