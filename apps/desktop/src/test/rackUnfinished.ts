// 途中のもの (src/test/unfinishedCases.ts) のうち、ラックの、選んで開いたチェーンと、確認と、名前の書き換え。
import { fireEvent, screen } from "@testing-library/react";
import { CHAIN, settled } from "./chainHarness";
import { project, track } from "./fixtures";
import { chainOfRack, macroOf, rackOf } from "./rackFixtures";
import type { Rack } from "../types";
import type { Unfinished } from "./unfinishedCases";

const [, drive, crush, filter] = CHAIN.map(({ id }) => id);
const rack = rackOf(70, chainOfRack(71, [drive ?? 0]), chainOfRack(72, [crush ?? 0]));
const withRacks = (racks: Rack[]) =>
  project({ tracks: [track({ devices: [...CHAIN], racks }), track({ id: 11, name: "Drums" })] });
const withMacro = withRacks([{ ...rack, macros: [macroOf(78)] }]);
const song = (racked: boolean) => withRacks(racked ? [rack] : []);

/** 欄を開いて、`name` のボタンを押す。 */
async function press(...names: string[]) {
  for (const name of ["Bass のデバイスチェーン", ...names]) {
    fireEvent.click(screen.getByRole("button", { name }));
    // oxlint-disable-next-line no-await-in-loop -- 前に押したものが出すボタンを、次に押す
    await settled();
  }
}
/** 確認が残っていれば、「Yes」を押す。 */
const agree = () => {
  for (const yes of screen.queryAllByRole("button", { name: "Yes" })) fireEvent.click(yes);
};
const FIRST = "Bass ラック 1 チェーン 1 (名前なし)";

export const RACK_CASES: Unfinished[] = [
  {
    what: "the chain of a rack that was opened",
    owner: "hooks/useRackFold.ts",
    begin: async () => {
      fireEvent.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
      await settled();
      fireEvent.click(screen.getByRole("button", { name: "Bass ラック 1 チェーン 2 (名前なし)" }));
      return () => {
        for (const row of document.querySelectorAll("[data-rack-chain]")) fireEvent.click(row);
      };
    },
    trace: '[data-rack-chain="72"][aria-expanded=true]',
    from: song(true),
    gone: song(false),
  },
  {
    what: "the question whether a rack goes",
    owner: "hooks/useRackWork.ts",
    begin: async () => {
      await press("Bass ラック 1 を消す");
      return agree;
    },
    trace: ".rack .confirm",
    from: song(true),
    gone: song(false),
  },
  {
    what: "the question whether a chain goes",
    owner: "hooks/useRackWork.ts",
    begin: async () => {
      await press(`${FIRST} を消す`);
      return agree;
    },
    trace: ".rack .confirm",
    from: song(true),
    // ラックもチェーンも残り、中のデバイスだけが変わる。
    gone: withRacks([rackOf(70, chainOfRack(71, [drive ?? 0, crush ?? 0]), chainOfRack(72, [filter ?? 0]))]),
  },
  {
    what: "a new name of a chain",
    owner: "hooks/useRackWork.ts",
    begin: async () => {
      await press(`${FIRST} の名前を変える`);
      const field = screen.getByRole("textbox", { name: `${FIRST} の新しい名前` });
      fireEvent.change(field, { target: { value: "Low" } });
      return () => {
        fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
      };
    },
    trace: ".chain-name-input",
    from: song(true),
    gone: withRacks([rackOf(70, chainOfRack(72, [crush ?? 0]))]),
  },
  {
    what: "a new name of a macro, in its drawer",
    owner: "hooks/useMacroWork.ts",
    begin: async () => {
      await press("Bass ラック 1 マクロ 1 の設定", "Bass ラック 1 マクロ 1 の名前を変える");
      const field = screen.getByRole("textbox", { name: "Bass ラック 1 マクロ 1 の新しい名前" });
      fireEvent.change(field, { target: { value: "Push" } });
      return () => {
        fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
      };
    },
    trace: ".macro-drawer",
    from: withMacro,
    gone: song(true),
  },
  {
    what: "the targets being chosen for a macro",
    owner: "hooks/useMacroMap.ts",
    begin: async () => {
      await press("Bass 2 Drive", "Bass ラック 1 マクロ 1 の設定", "Bass ラック 1 マクロ 1 の先を、つまみを押して選ぶ");
      return () => {
        for (const part of document.querySelectorAll('[data-map$="/drive_db"]')) fireEvent.click(part);
      };
    },
    trace: ".rack .pickable",
    from: withMacro,
    gone: song(true),
  },
];
