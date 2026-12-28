// 途中のもの (ドラッグ、打ちかけ、確認) の始め方と終わり方。確かめるのは src/test/unfinished.test.tsx。
import { fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import type { Mapping, Project } from "../types";
import { CHAIN, down, move, settled, up } from "./chainHarness";
import { chordDevice } from "./deviceFixtures";
import { clip, note, project, track, transport } from "./fixtures";
import { PRESET_CASES } from "./presetUnfinished";
import { LANE_CASES } from "./laneScreens";
import { RECORDING_CASES } from "./recordingUnfinished";
import { WARP_CASES } from "./warpScreens";

const PAN: Mapping = {
  id: 90,
  source: { input: null, channel: 1, control: { cc: 10 } },
  target: { type: "track_mix", track: 11, param: "pan" },
  range: { from: -1, to: 1 },
};
const RIFF = clip({ name: "Riff", notes: [note({ id: 100, pitch: 48, start: 1 })] });
const bass = (change: object = {}) => track({ devices: [...CHAIN], clips: [RIFF, null], ...change });
const song = (first = bass(), change: Partial<Project> = {}): Project =>
  project({ tracks: [first, track({ id: 11, name: "Drums" })], mappings: [PAN], ...change });
export const SONG = song();
const NO_TRACK = project({ tracks: [track({ id: 11, name: "Drums" })], mappings: [PAN] });

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const box = (name: string) => screen.getByRole("textbox", { name });
const press = async (name: string) => {
  fireEvent.click(button(name));
  await settled();
};
const enter = () => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
};
const type = (field: HTMLElement, text: string) => {
  field.focus();
  fireEvent.change(field, { target: { value: text } });
};
/** つかんで動かしたところ。戻り値は、いまそこにあるものの上で離す。 */
function carry(find: () => Element): () => void {
  down(find(), 10, 10);
  move(find(), 60, 40);
  return () => {
    move(find(), 60, 40);
    up(find(), 60, 40);
  };
}

export interface Unfinished {
  what: string;
  /** その状態を持つもの。 */
  owner: string;
  /** 途中にする。戻り値は、終わりの操作。 */
  begin: () => Promise<() => void>;
  /** 途中のあいだだけ見えるもの。 */
  trace: string;
  /** 付いていたものが、無くなった・替わった中身。 */
  gone: Project;
  /** はじめと、戻ったあとの中身 (書かなければ SONG)。 */
  from?: Project;
  /** 付いているものが文書の外にあるとき、それを無くす・戻す。 */
  outside?: (there: boolean) => void;
}
const openChain = () => press("Bass のデバイスチェーン");
const gain = () => screen.getByRole("slider", { name: /^Bass 5 Gain/u });

export const CASES: Unfinished[] = [
  {
    what: "a note being dragged",
    owner: "hooks/useLineDrag.ts",
    begin: async () => {
      await press("Bass シーン1 Riff");
      vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
      return carry(() => button(/拍目のノート/u));
    },
    trace: ".note.dragging",
    gone: song(bass({ clips: [{ ...RIFF, notes: [] }, null] })),
  },
  {
    what: "a chosen note",
    owner: "hooks/useNoteChoice.ts",
    begin: async () => {
      await press("Bass シーン1 Riff");
      fireEvent.click(button(/拍目のノート/u), { detail: 0 });
      return () => {
        fireEvent.keyDown(document.querySelector(".roll") ?? document.body, { key: "Delete" });
      };
    },
    trace: ".note.chosen",
    gone: song(bass({ clips: [{ ...RIFF, notes: [] }, null] })),
  },
  {
    what: "a clip being carried",
    owner: "hooks/useSlotDrag.ts",
    begin: () => {
      document.elementFromPoint = () => button(/^Drums シーン1/u);
      return Promise.resolve(carry(() => button("Bass シーン1 Riff")));
    },
    trace: ".lifted",
    gone: song(bass({ clips: [null, null] })),
  },
  {
    what: "a device being carried",
    owner: "hooks/useChainDrag.ts",
    begin: async () => {
      await openChain();
      return carry(() => button("Bass 6 EQ を並べ替える"));
    },
    trace: ".device.dragging, .drop-last, .drop-before",
    gone: song(bass({ devices: CHAIN.slice(0, 5) })),
  },
  {
    what: "a dial being turned",
    owner: "hooks/useTurn.ts",
    begin: async () => {
      await openChain();
      await press("Bass 5 Gain");
      return carry(gain);
    },
    trace: ".dial.dragging",
    gone: song(bass({ devices: CHAIN.slice(0, 4) })),
  },
  {
    what: "a value being typed over a dial",
    owner: "components/ParamDial.tsx",
    begin: async () => {
      await openChain();
      await press("Bass 5 Gain");
      fireEvent.doubleClick(gain());
      type(screen.getByRole("textbox", { name: /の新しい値$/u }), "-3");
      return enter;
    },
    trace: ".dial.typing",
    gone: song(bass({ devices: CHAIN.slice(0, 4) })),
  },
  {
    what: "a value being typed over a dial before the source",
    owner: "components/ParamDial.tsx",
    begin: async () => {
      await openChain();
      await press("Bass 1 Chord");
      fireEvent.doubleClick(screen.getByRole("slider", { name: "Bass 1 Chord Note 1" }));
      type(screen.getByRole("textbox", { name: /の新しい値$/u }), "4");
      return enter;
    },
    trace: ".dial.typing",
    from: song(bass({ devices: [chordDevice(), ...track().devices] })),
    gone: song(bass({ devices: track().devices })),
  },
  {
    what: "the question before removing a device",
    owner: "hooks/useRemoval.ts",
    begin: async () => {
      await openChain();
      await press("Bass 6 EQ を消す");
      return enter;
    },
    trace: "[role=alertdialog]",
    gone: song(bass({ devices: CHAIN.slice(0, 5) })),
  },
  {
    what: "the question before removing a track",
    owner: "hooks/useHeadMode.ts",
    begin: async () => {
      await press("Bass を消す");
      return enter;
    },
    trace: "[role=alertdialog]",
    gone: NO_TRACK,
  },
  {
    what: "a new name of a track",
    owner: "hooks/useHeadMode.ts",
    begin: () => {
      fireEvent.doubleClick(button("Bass の名前を変える"));
      type(box("Bass の新しい名前"), "Sub");
      return Promise.resolve(enter);
    },
    trace: ".track-name-input",
    gone: NO_TRACK,
  },
  {
    what: "a loop range",
    owner: "hooks/useDrafts.ts",
    begin: () => {
      type(box("ループの始まり"), "2:1");
      return Promise.resolve(enter);
    },
    trace: 'input[value="2:1"]',
    gone: song(bass(), { transport: transport({ loop: { enabled: false, start: 1, end: 9 } }) }),
  },
  {
    what: "the range of a mapping",
    owner: "hooks/useDrafts.ts",
    begin: async () => {
      await press("音声の設定");
      await press("Map");
      type(screen.getByRole("textbox", { name: /左端の値$/u }), "-0.25");
      return enter;
    },
    trace: 'input[value="-0.25"]',
    gone: song(bass(), { mappings: [] }),
  },
  ...RECORDING_CASES,
  ...PRESET_CASES,
  ...LANE_CASES,
  ...WARP_CASES,
];
