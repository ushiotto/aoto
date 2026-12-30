// 途中のもの (src/test/unfinishedCases.ts) のうち、見つけた音のもの。取り込みの結果の言葉は、頼んだ文書と音に付いている。
import { act, fireEvent, screen } from "@testing-library/react";
import { answering, external } from "./appHarness";
import { settled } from "./chainHarness";
import { FOUND_SONG, foundApp, foundBut } from "./foundScene";
import { carryTo } from "./fileCarry";
import { carrySound } from "./foundCarry";
import { choose, openHearing } from "./hearScene";
import { button } from "./screenSteps";
import { DRUMS, indexedShelf, openSounds, shelfBecomes, sound } from "./soundScene";
import type { Unfinished } from "./unfinishedCases";

export const FOUND_CASES: Unfinished[] = [
  {
    what: "the word on an import of a found sound",
    owner: "hooks/useFoundImport.ts",
    begin: async () => {
      shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav")] }));
      answering(foundApp);
      await openSounds();
      fireEvent.click(screen.getByRole("option", { name: /Kick/u }));
      await settled();
      fireEvent.click(await button("取り込むだけ"));
      await settled();
      return () => {
        // 離すものも、確かめるものもない。
      };
    },
    trace: ".found-sound output",
    from: FOUND_SONG,
    gone: FOUND_SONG,
    // ほかの文書を開いて、戻る。
    outside: (there) => {
      act(() => {
        external({ document: `00000000000000${there ? "a1" : "b2"}.0` }, { op: "show" });
      });
    },
  },
  {
    what: "the refusal of a found sound that was to be heard",
    owner: "hooks/usePreview.ts",
    begin: async () => {
      await openHearing();
      await choose(/Kick/u);
      answering(foundBut("sound_play", { kind: "not_answering", message: "the disk is gone" }));
      fireEvent.click(await button("Kick.wav を鳴らす"));
      await settled();
      return () => {
        // 離すものも、確かめるものもない。
      };
    },
    trace: ".found-sound p.error",
    from: FOUND_SONG,
    gone: FOUND_SONG,
    // ほかの音を選んで、戻る。
    outside: (there) => {
      fireEvent.click(screen.getByRole("option", { name: there ? /Kick/u : /Snare/u }));
    },
  },
  {
    what: "a found sound being carried",
    owner: "hooks/useSlotDrag.ts",
    begin: async () => {
      await openHearing();
      const drop = carrySound(/Kick/u, "Voice シーン1");
      return () => {
        drop();
      };
    },
    trace: ".sound-row.carrying",
    from: FOUND_SONG,
    // 行き先のトラックが消えた。
    gone: { ...FOUND_SONG, tracks: [] },
  },
  {
    what: "a file from the Finder over a slot",
    owner: "hooks/useFileDrop.ts",
    begin: () => Promise.resolve(carryTo("Voice シーン1")),
    trace: ".drop-note",
    from: FOUND_SONG,
    gone: { ...FOUND_SONG, tracks: [] },
  },
];
