import type { Action, Alone, Intent } from "../logic/action";
import { whole } from "../logic/onWay";
import {
  followed,
  grabFlag,
  liveFlag,
  pulledFlags,
  type Change,
  type FlagHold,
  type Opened,
} from "../logic/rulerFlags";
import type { Scale } from "../logic/songRuler";
import type { Project } from "../types";
import { useBound } from "./useBound";
import { useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";

/** 旗 1 種類の決まり: どこに並んでいて、どう引き、何を送るか。 */
export interface FlagKind<Own extends Change, Flag> {
  /** 答えを待つ並びの名前。 */
  name: string;
  /** 旗に付ける、変化の拍。閉じたあとのフォーカスの戻り先を探すのに使う。 */
  attribute: string;
  changesOf: (project: Project) => readonly Own[];
  same: (a: readonly Own[], b: readonly Own[]) => boolean;
  pull: (hold: FlagHold<Own>, to: { x: number; fine: boolean }, scale: Scale) => FlagHold<Own>;
  drop: (hold: FlagHold<Own>) => { to: readonly Own[]; action: Alone } | null;
  flags: (scale: Scale, changes: readonly Own[], hold: FlagHold<Own> | null) => readonly Flag[];
  /** `at` に置く。 */
  add: (at: number) => Intent;
  /** `at` に置く代わりに開く、もうある変化の拍。無ければ、置く。 */
  taken: (changes: readonly Own[], at: number) => number | undefined;
}

export interface FlagHand<Own extends Change, Flag> {
  flags: readonly Flag[];
  /** 旗を引いているか。 */
  pulling: boolean;
  press: (e: Pointer, at: number) => void;
  handlers: LineDrag<FlagHold<Own>>["handlers"];
  /** 下の欄を開いている変化。 */
  open: Own | null;
  /** それを、置いたばかりか。 */
  added: boolean;
  /** 欄を開く。開いているものなら、閉じる。 */
  toggle: (at: number) => void;
  close: () => void;
  /** `at` に変化を置いて、欄を開く。もうあれば、開くだけ。 */
  add: (at: number) => void;
}

/** 目盛りの上の旗: 押せば下の欄に開き、引けば移す。離したときにだけ、1 つ送る。 */
export function useFlagHand<Own extends Change, Flag>(
  kind: FlagKind<Own, Flag>,
  project: Project,
  scale: Scale,
  run: (action: Action) => void,
): FlagHand<Own, Flag> {
  const all = kind.changesOf(project);
  const way = useOnWay(kind.name, all, whole<readonly Own[]>(kind.same), run);
  const [opened, setOpened] = useBound<Opened<Own>>((own) => followed(own, all));
  const show = (at: number, now: readonly Own[], added = false) => {
    setOpened({ at, all: now, added });
  };
  const close = () => {
    document.querySelector<HTMLElement>(`[${kind.attribute}="${opened?.at ?? ""}"]`)?.focus();
    setOpened(null);
  };
  const toggle = (at: number) => {
    if (opened?.at === at) close();
    else show(at, all);
  };
  const { drag, grab, handlers } = useLineDrag<readonly Own[], FlagHold<Own>>({
    way,
    // 旗は動くので、動かない目盛りで測る。
    area: (e) => (e.currentTarget.closest(".song-ruler") ?? e.currentTarget).getBoundingClientRect(),
    live: (hold) => liveFlag(hold, kind.same(hold.all, way.line), scale),
    to: (hold, e) => kind.pull(hold, { x: e.clientX, fine: e.metaKey }, scale),
    drop: (last) => {
      if (last.to === null) toggle(last.from);
      return kind.drop(last);
    },
  });
  return {
    flags: kind.flags(scale, drag ? pulledFlags(drag) : way.line, drag),
    pulling: drag !== null && drag.to !== null,
    press: (e, at) => {
      if (e.button === 0) grab(e, grabFlag(e.clientX, at, way.line, scale));
    },
    handlers,
    open: all.find(({ at }) => at === opened?.at) ?? null,
    added: opened?.added ?? false,
    toggle,
    close,
    add: (at) => {
      const taken = kind.taken(all, at);
      if (taken === undefined)
        run({
          alone: kind.add(at),
          passed: (view) => {
            show(at, kind.changesOf(view.project), true);
          },
        });
      else show(taken, all);
    },
  };
}
