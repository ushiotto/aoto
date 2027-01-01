// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、利用者のディスクにあるもの (プリセット、ライブラリ、音のフォルダ、キーの割り当て)。
import { screen } from "@testing-library/react";
import { answering } from "./appHarness";
import {
  click,
  ENTRIES,
  enterName,
  libraryBecomes,
  openChainPresets,
  openFilterPresets,
  presetApp,
} from "./presetScene";
import { KEY_SCREENS } from "./keyScreens";
import { button } from "./screenSteps";
import { SOUND_SCREENS } from "./soundScreens";
import { RACK_SCREENS } from "./rackScreens";

async function library(open: () => Promise<void>) {
  libraryBecomes(ENTRIES);
  answering(presetApp);
  await open();
}

export const PRESET_SCREENS: Record<string, () => Promise<unknown>> = {
  ...RACK_SCREENS,
  ...SOUND_SCREENS,
  ...KEY_SCREENS,
  "the presets of a chain": async () => {
    await library(openChainPresets);
    await button("Bass を当てる");
  },
  "the presets of a device": async () => {
    await library(openFilterPresets);
    await button("Warm を当てる");
  },
  "a preset being named": async () => {
    await library(openChainPresets);
    await click("保存…");
    await screen.findByRole("textbox", { name: "保存するプリセットの名前" });
  },
  "a preset being renamed": async () => {
    await library(openChainPresets);
    await click("Warm の名前を変える");
    await screen.findByRole("textbox", { name: "Warm の新しい名前" });
  },
  "the question before replacing a preset": async () => {
    await library(openChainPresets);
    await click("保存…");
    await enterName("保存するプリセットの名前", "Bass");
    await button("置き換える");
  },
  "the question before deleting a preset": async () => {
    await library(openChainPresets);
    await click("Warm を消す");
    await button("消す");
  },
  "a library that cannot be read": async () => {
    libraryBecomes({ kind: "rejected", message: "the folder is not there" });
    await openChainPresets();
    await button("読み直す");
  },
  "the folder of the library": async () => {
    await library(async () => {
      await click("音声の設定");
      await click("Lib");
    });
    await button("フォルダを選ぶ…");
  },
};
