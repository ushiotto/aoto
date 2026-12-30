// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、MIDI ファイルのもの。
import { vi } from "vitest";
import * as api from "../api";
import { answering } from "./appHarness";
import { carryTo } from "./fileCarry";
import { LISTING, PLACED } from "./midiFileHarness";
import { button, dialog, nameOf, press, shown } from "./screenSteps";

const open = async () => {
  vi.mocked(api.pickMidiFile).mockResolvedValue("/tmp/break.mid");
  answering({ midi_listing: LISTING, midi_placed: PLACED });
  carryTo("Bass シーン2", ["/tmp/break.mid"])();
  await dialog("MIDI ファイルのトラックを置く");
  // 読めるまでは、押しても置けない。
  await shown("button", "置く", (element) => nameOf(element) === "置く" && !element.hasAttribute("aria-disabled"));
};

export const MIDI_FILE_SCREENS: Record<string, () => Promise<unknown>> = {
  "the tracks of a MIDI file": open,
  "a MIDI file that was placed": async () => {
    await open();
    await press("置く");
    await button("MIDI ファイルの結果を片づける");
    answering({});
  },
};
