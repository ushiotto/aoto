import type { Action } from "../logic/action";
import { findHost, type ChainHost } from "../logic/host";
import { addMacro, macroAdded, macrosOf, removeMacro, renameMacro, unmapMacro } from "../logic/macros";
import { macroKey } from "../logic/owner";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import { racksOf } from "../logic/racks";
import type { Macro, MacroId, MacroTarget, Rack } from "../types";
import { useBound } from "./useBound";
import { useMacroMap, type MacroMap } from "./useMacroMap";

/** 設定を開いているマクロ。`naming` は、名前を書き換えているか。 */
interface Drawer {
  macro: MacroId;
  naming: boolean;
}

export interface MacroWork {
  /** 設定を開いているマクロ。どれも開いていなければ null。 */
  open: MacroId | null;
  naming: boolean;
  toggle: (macro: Macro) => void;
  name: () => void;
  /** 書き換えの欄から、フォーカスがよそへ出た。 */
  leave: () => void;
  /** 書き換えをやめる。フォーカスは、始めたボタンに戻る。 */
  dismiss: () => void;
  rename: (macro: Macro, typed: string) => void;
  add: () => void;
  remove: (macro: Macro) => void;
  unmap: (macro: Macro, target: MacroTarget) => void;
  /** 先を、つまみを押して選ぶ。 */
  map: MacroMap;
  /** もう先のパラメータの行へ、フォーカスを移す。 */
  reveal: (key: string) => void;
}

const knobOf = (macro: MacroId) => `[${OWNER_ATTRIBUTE}="${macroKey(macro)}"] [role=slider]`;
const NAME = ".macro-name";
/** 先 1 つの行の印。 */
export const TARGET_ATTRIBUTE = "data-target";
const rangeOf = (key: string) => `[${TARGET_ATTRIBUTE}="${key}"] input`;

/** ラック 1 つのマクロを直す。`land` は、ラックの枠の中の、その CSS セレクターの部品にフォーカスを置く。 */
export function useMacroWork(
  host: ChainHost,
  rack: Rack,
  run: (action: Action) => void,
  land: (at: string) => void,
): MacroWork {
  const [drawer, setDrawer] = useBound<Drawer>((held) =>
    macrosOf(rack).some(({ id }) => id === held.macro) ? held : null,
  );
  const reveal = (key: string) => {
    land(rangeOf(key));
  };
  const map = useMacroMap(host, rack, drawer?.macro ?? null, run, reveal);
  const settle = () => {
    setDrawer((held) => held && { ...held, naming: false });
  };
  return {
    map,
    reveal,
    open: drawer?.macro ?? null,
    naming: drawer?.naming ?? false,
    toggle: ({ id }) => {
      setDrawer(drawer?.macro === id ? null : { macro: id, naming: false });
    },
    name: () => {
      setDrawer((held) => held && { ...held, naming: true });
    },
    leave: settle,
    dismiss: () => {
      settle();
      land(NAME);
    },
    rename: (macro, typed) => {
      settle();
      land(NAME);
      const command = renameMacro(host, macro, typed);
      if (command) run(command);
    },
    add: () => {
      run({
        alone: addMacro(host, rack),
        passed: ({ project }) => {
          const now = findHost(project, host.id);
          const added = macroAdded(rack, now && racksOf(now).find(({ id }) => id === rack.id));
          if (added === null) return;
          setDrawer({ macro: added, naming: false });
          land(knobOf(added));
        },
      });
    },
    remove: (macro) => {
      const all = macrosOf(rack);
      const at = all.indexOf(macro);
      const next = all[at + 1] ?? all[at - 1];
      setDrawer(null);
      land(next === undefined ? ".macro-add" : knobOf(next.id));
      run(removeMacro(host, macro));
    },
    unmap: (macro, target) => {
      land(NAME);
      run(unmapMacro(host, macro, target));
    },
  };
}
