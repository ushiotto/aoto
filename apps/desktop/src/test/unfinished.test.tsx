// 途中のもの (ドラッグ、打ちかけ、消してよいかの確認) は、付いていたものと一緒に終わる: CLI が消し、Undo で同じ ID のまま戻っても、
// 続きにならず、終わりの操作 (離す、Enter) は何も送らない。途中の状態を足したら、ここにも 1 件足す (下の検査が、足りないものを言う)。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Mapping, Project } from "../types";
import { answering, external, renderApp, requests, serve } from "./appHarness";
import { CHAIN, chainApp, down, move, settled, up } from "./chainHarness";
import { clip, note, project, track, transport, view } from "./fixtures";
import { guiSources } from "./sources";

vi.mock(import("../api"));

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
const SONG = song();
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

interface Unfinished {
  what: string;
  /** その状態を持つもの。 */
  owner: string;
  /** 途中にする。戻り値は、終わりの操作。 */
  begin: () => Promise<() => void>;
  /** 途中のあいだだけ見えるもの。 */
  trace: string;
  /** 付いていたものが、無くなった・替わった中身。 */
  gone: Project;
}
const openChain = () => press("Bass のデバイスチェーン");
const gain = () => screen.getByRole("slider", { name: /^Bass 5 Gain/u });

const CASES: Unfinished[] = [
  {
    what: "a note being dragged",
    owner: "hooks/useNoteDrag.ts",
    begin: async () => {
      await press("Bass シーン1 Riff");
      vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
      return carry(() => button(/拍目のノート/u));
    },
    trace: ".note.dragging",
    gone: song(bass({ clips: [{ ...RIFF, notes: [] }, null] })),
  },
  {
    what: "a clip being carried",
    owner: "hooks/useClipDrag.ts",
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
    owner: "components/TextFields.tsx",
    begin: () => {
      type(box("ループの始まり"), "2:1");
      return Promise.resolve(enter);
    },
    trace: 'input[value="2:1"]',
    gone: song(bass(), { transport: transport({ loop: { enabled: false, start: 1, end: 9 } }) }),
  },
  {
    what: "the range of a mapping",
    owner: "components/TextFields.tsx",
    begin: async () => {
      await press("音声の設定");
      await press("Map");
      type(screen.getByRole("textbox", { name: /左端の値$/u }), "-0.25");
      return enter;
    },
    trace: 'input[value="-0.25"]',
    gone: song(bass(), { mappings: [] }),
  },
];

test.each(CASES)("$what ends with what it belongs to, and is not taken up again", async ({ begin, trace, gone }) => {
  serve(view({ project: SONG }));
  answering(chainApp);
  await renderApp();
  const finish = await begin();
  expect(document.querySelector(trace), "途中になっていません").not.toBeNull();
  const before = requests().length;
  act(() => {
    external({ project: gone, revision: 1 }, { op: "show" });
  });
  await settled();
  expect(document.querySelector(trace)).toBeNull();
  act(() => {
    external({ project: SONG, revision: 2 }, { op: "show" });
  });
  await settled();
  expect(document.querySelector(trace)).toBeNull();
  finish();
  await settled();
  expect(requests().slice(before)).toEqual([]);
});

test("everything that holds something unfinished is in the list above", () => {
  const holders = guiSources()
    .filter(({ text }) => /\b(?:useBound|usePointerHold|liveDrafts|askingNow)\b[<(]/u.test(text))
    .map(({ path }) => path)
    .filter((path) => !/^(?:hooks\/(?:useBound|usePointerHold)|logic\/\w+)\.ts$/u.test(path));
  expect(
    new Set(holders),
    "途中の状態を持つものを足したら、src/test/unfinished.test.tsx の CASES に 1 件足してください (付いていたものが消え、同じ ID で戻っても、続きにしないこと)。",
  ).toEqual(new Set(CASES.map(({ owner }) => owner)));
});
