import type { RefObject } from "react";
import type { Action, ScreenCommand } from "../logic/action";
import { findHost, type ChainHost } from "../logic/host";
import {
  addChain,
  chainAdded,
  duplicateChain,
  removeChain,
  removeRack,
  renameChain,
  toggleRackBypass,
  ungroupRack,
} from "../logic/rackEdit";
import { membersOf, racksOf, spotByLine, type RackLine, type Spot } from "../logic/racks";
import type { Rack, RackChain, RackChainId } from "../types";
import { useBound } from "./useBound";
import { useLanding } from "./useLanding";
import { useMacroWork, type MacroWork } from "./useMacroWork";

/** 途中の仕事: 消してよいかの確認 (`devices` は、一緒に消えるデバイス) か、名前の書き換え。`chain` が null なら、ラックのこと。 */
type Work = { doing: "asking"; chain: RackChainId | null; devices: string } | { doing: "naming"; chain: RackChainId };

const devicesOf = (rack: Rack, chain: RackChainId | null): string | undefined =>
  (chain === null ? membersOf(rack) : rack.chains.find(({ id }) => id === chain)?.devices)?.join();

/** 尋ねている・書き換えているものが、見ていたままあるか。中身が変わったら、確認は閉じる。 */
const live = (work: Work, rack: Rack): Work | null => {
  const now = devicesOf(rack, work.chain);
  return now === undefined || (work.doing === "asking" && work.devices !== now) ? null : work;
};

const row = (chain: RackChainId) => `[data-rack-chain="${chain}"]`;
/** 途中の仕事を始めたボタン。 */
function originOf(work: Work | null): string {
  if (work?.doing === "naming") return ".chain-name";
  return work?.chain === null ? ".rack-remove" : ".chain-remove";
}

export interface RackWork {
  /** ラックの枠に付ける。 */
  root: RefObject<HTMLLIElement | null>;
  askingRack: boolean;
  askingChain: RackChainId | null;
  naming: RackChainId | null;
  askRack: () => void;
  /** チェーンを消す。中にデバイスがあれば、先に尋ねる。 */
  askChain: (chain: RackChain) => void;
  name: (chain: RackChain) => void;
  /** 書き換えの欄から、フォーカスがよそへ出た。 */
  leave: () => void;
  /** やめる。フォーカスは、始めたボタンに戻る。 */
  dismiss: () => void;
  confirmRack: () => void;
  confirmChain: (chain: RackChain) => void;
  rename: (chain: RackChain, typed: string) => void;
  add: () => void;
  /** チェーンを複製する。できたものを開き、フォーカスを置く。 */
  duplicate: (chain: RackChain) => void;
  ungroup: () => void;
  /** ラックまるごとのバイパスを、切り替える。 */
  bypass: () => void;
  macros: MacroWork;
}

/** ラック 1 つを直す。`land` は、ラックが消える・ほどけるときに、欄の中の隣へフォーカスを移す。`show` は、足したチェーンを開く。 */
export function useRackWork(
  host: ChainHost,
  { rack, lead }: RackLine,
  run: (action: Action) => void,
  { land, show }: { land: (at: Spot | null) => void; show: (chain: RackChainId) => void },
): RackWork {
  const [work, setWork] = useBound<Work>((held) => live(held, rack));
  const inside = useLanding<HTMLLIElement, string>((root, at) =>
    at === null ? null : root.querySelector<HTMLElement>(at),
  );
  const macros = useMacroWork(host, rack, run, inside.land);
  const drop = (chain: RackChain) => {
    setWork(null);
    const at = rack.chains.indexOf(chain);
    const next = rack.chains[at + 1] ?? rack.chains[at - 1];
    inside.land(next === undefined ? null : row(next.id));
    run(removeChain(host, rack, chain));
  };
  /** チェーンを 1 本増やす。増えたものを開いて、フォーカスを置く。 */
  const grow = (command: ScreenCommand) => {
    run({
      alone: command,
      passed: ({ project }) => {
        const now = findHost(project, host.id);
        const added = chainAdded(rack, now && racksOf(now).find(({ id }) => id === rack.id));
        if (added === null) return;
        show(added);
        inside.land(row(added));
      },
    });
  };
  return {
    root: inside.root,
    macros,
    askingRack: work?.doing === "asking" && work.chain === null,
    askingChain: work?.doing === "asking" ? work.chain : null,
    naming: work?.doing === "naming" ? work.chain : null,
    askRack: () => {
      setWork({ doing: "asking", chain: null, devices: membersOf(rack).join() });
    },
    askChain: (chain) => {
      if (chain.devices.length === 0) drop(chain);
      else setWork({ doing: "asking", chain: chain.id, devices: chain.devices.join() });
    },
    name: (chain) => {
      setWork({ doing: "naming", chain: chain.id });
    },
    leave: () => {
      setWork(null);
    },
    dismiss: () => {
      setWork(null);
      inside.land(originOf(work));
    },
    confirmRack: () => {
      setWork(null);
      land(spotByLine(host, lead));
      run(removeRack(host, rack));
    },
    confirmChain: drop,
    rename: (chain, typed) => {
      setWork(null);
      inside.land(".chain-name");
      const command = renameChain(host, rack, chain, typed);
      if (command) run(command);
    },
    add: () => {
      grow(addChain(host, rack));
    },
    duplicate: (chain) => {
      grow(duplicateChain(host, rack, chain));
    },
    bypass: () => {
      run(toggleRackBypass(host, rack));
    },
    ungroup: () => {
      // ほどくと、中のデバイスの行は作り直されるので、通ってから置く。
      run({
        alone: ungroupRack(host, rack),
        passed: () => {
          land({ device: lead });
        },
      });
    },
  };
}
