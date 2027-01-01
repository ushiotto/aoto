// 途中のもの (src/test/unfinishedCases.ts) のうち、右の欄のもの (プリセットと、見つけた音と、パッドと、ラック)。欄はデバイスに、名前と確認はライブラリのプリセットに付いている。
import { act, fireEvent, screen } from "@testing-library/react";
import { external } from "./appHarness";
import { project, track } from "./fixtures";
import { FOUND_CASES } from "./foundUnfinished";
import { ASSET_CASES } from "./assetUnfinished";
import { PAD_CASES } from "./padUnfinished";
import { click, ENTRIES, libraryBecomes, openChainPresets, openFilterPresets, SONG, WARM } from "./presetScene";
import { RACK_CASES } from "./rackUnfinished";
import type { Unfinished } from "./unfinishedCases";
import { WIDE_CASES } from "./wideUnfinished";

const [bass] = SONG.tracks;
const without = project({ tracks: [{ ...track(), ...bass, devices: (bass?.devices ?? []).slice(0, 3) }] });

/** CLI が、Warm を消す・同じ名前で保存し直す。 */
const warm = (there: boolean) => {
  libraryBecomes(there ? ENTRIES : ENTRIES.filter(({ name }) => name !== "Warm"));
  act(() => {
    external(
      {},
      there ? { op: "preset_save", name: "Warm", track: 1 } : { op: "preset_delete", name: "Warm", seen: WARM },
    );
  });
};
const pressIfThere = (name: string) => () => {
  const found = screen.queryByRole("button", { name });
  if (found !== null) fireEvent.click(found, { detail: 1 });
};

export const PRESET_CASES: Unfinished[] = [
  ...FOUND_CASES,
  ...WIDE_CASES,
  ...PAD_CASES,
  ...ASSET_CASES,
  ...RACK_CASES,
  {
    what: "the presets of a device",
    owner: "hooks/usePresetAim.ts",
    begin: async () => {
      libraryBecomes(ENTRIES);
      await openFilterPresets();
      return pressIfThere("Warm を当てる");
    },
    trace: ".presets",
    from: SONG,
    gone: without,
  },
  {
    what: "a new name of a preset",
    owner: "hooks/usePresetSteps.ts",
    begin: async () => {
      libraryBecomes(ENTRIES);
      await openChainPresets();
      await click("Warm の名前を変える");
      fireEvent.change(screen.getByRole("textbox", { name: "Warm の新しい名前" }), { target: { value: "Cold" } });
      return () => {
        const field = screen.queryByRole("textbox", { name: "Warm の新しい名前" });
        if (field !== null) fireEvent.keyDown(field, { key: "Enter" });
      };
    },
    trace: '[aria-label="Warm の新しい名前"]',
    from: SONG,
    gone: SONG,
    outside: warm,
  },
  {
    what: "the question before deleting a preset",
    owner: "hooks/usePresetSteps.ts",
    begin: async () => {
      libraryBecomes(ENTRIES);
      await openChainPresets();
      await click("Warm を消す");
      return pressIfThere("消す");
    },
    trace: "[role=alertdialog]",
    from: SONG,
    gone: SONG,
    outside: warm,
  },
];
