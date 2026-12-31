import type { Action } from "../logic/action";
import { whole } from "../logic/onWay";
import type { Scale } from "../logic/songRuler";
import {
  addChange,
  changeAt,
  changesOf,
  dropFlag,
  flagsIn,
  followed,
  grabFlag,
  liveFlag,
  pulledFlags,
  pullFlag,
  sameChanges,
  type Changes,
  type Flag,
  type FlagHold,
  type Opened,
} from "../logic/songSignature";
import type { Project, SignatureChange } from "../types";
import { useBound } from "./useBound";
import { useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";

/** 旗に付ける、変化の拍。閉じたあとのフォーカスの戻り先を探すのに使う。 */
export const FLAG_ATTRIBUTE = "data-signature-at";

export interface SignatureHand {
  flags: readonly Flag[];
  /** 旗を引いているか。 */
  pulling: boolean;
  press: (e: Pointer, at: number) => void;
  handlers: LineDrag<FlagHold>["handlers"];
  /** 下の欄を開いている変化。 */
  open: SignatureChange | null;
  /** 欄を開く。開いているものなら、閉じる。 */
  toggle: (at: number) => void;
  close: () => void;
  /** `at` に変化を置いて、欄を開く。もうあれば、開くだけ。 */
  add: (at: number) => void;
}

const CHANGES = whole<Changes>(sameChanges);

/** 目盛りの上の拍子の変化: 押せば下の欄に開き、引けば移す。離したときにだけ、1 つ送る。 */
export function useSongSignature(project: Project, scale: Scale, run: (action: Action) => void): SignatureHand {
  const all = changesOf(project);
  const way = useOnWay("signatures", all, CHANGES, run);
  const [opened, setOpened] = useBound<Opened>((own) => followed(own, all));
  const show = (at: number, now: Changes) => {
    setOpened({ at, all: now });
  };
  const close = () => {
    document.querySelector<HTMLElement>(`[${FLAG_ATTRIBUTE}="${opened?.at ?? ""}"]`)?.focus();
    setOpened(null);
  };
  const toggle = (at: number) => {
    if (opened?.at === at) close();
    else show(at, all);
  };
  const { drag, grab, handlers } = useLineDrag<Changes, FlagHold>({
    way,
    // 旗は動くので、動かない目盛りで測る。
    area: (e) => (e.currentTarget.closest(".song-ruler") ?? e.currentTarget).getBoundingClientRect(),
    live: (hold) => liveFlag(hold, way.line, scale),
    to: (hold, e) => pullFlag(hold, { x: e.clientX, fine: e.metaKey }, scale),
    drop: (last) => {
      if (last.to === null) toggle(last.from);
      return dropFlag(last);
    },
  });
  return {
    flags: flagsIn(scale.seen, scale.width, scale.meter, drag ? pulledFlags(drag) : way.line, drag),
    pulling: drag !== null && drag.to !== null,
    press: (e, at) => {
      if (e.button === 0) grab(e, grabFlag(e.clientX, at, way.line, scale));
    },
    handlers,
    open: (opened && changeAt(project, opened.at)) ?? null,
    toggle,
    close,
    add: (at) => {
      if (changeAt(project, at)) show(at, all);
      else
        run({
          alone: addChange(at),
          passed: (view) => {
            show(at, changesOf(view.project));
          },
        });
    },
  };
}
