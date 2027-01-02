// 線が動かしている値の知らせ (`MovingChange`) から、部品の名前ごとの、いま鳴っている値を引く表を作る。数えるのはアプリ (Rust の `Moment::moving`) で、ここでは数えない。
import type { DeviceId, DocumentId, MovingChange, MovingTarget, ParamId, ParamValue, View } from "../types";
import type { SentCommand } from "./action";
import type { KnobParam } from "./chain";
import { nameOf } from "./driven";
import { resumeAt } from "./laneCommands";
import { macroKey, sendKey, type Owner } from "./owner";

/** 手元の並びと、その値。並びは、文書と番号で見分ける。 */
export interface Moved {
  document: DocumentId;
  list: number;
  /** 並びのとおりの、部品の名前 (`data-map` と同じ書き方)。 */
  names: readonly string[];
  targets: readonly MovingTarget[];
  values: ReadonlyMap<string, ParamValue>;
}

const valuesOf = (names: readonly string[], values: MovingChange["values"]): Moved["values"] =>
  new Map(
    names.flatMap((name, place) => {
      const value = values[place] ?? null;
      return value === null ? [] : [[name, value] as const];
    }),
  );

/** 知らせを受け取ったあとの手元。並びのない知らせは、手元の並びのものだけを受け取り、ほかの並びのもの (遅れて届いたもの) は捨てる。 */
export function received(before: Moved | null, change: MovingChange): Moved | null {
  const { document, list, targets, values } = change;
  if (targets !== undefined) {
    const names = targets.map(({ track, target }) => nameOf(track, target));
    return { document, list, names, targets, values: valuesOf(names, values) };
  }
  if (before?.document !== document || before.list !== list) return before;
  return { ...before, values: valuesOf(before.names, values) };
}

/** 文書 `document` の部品 `name` の、いま鳴っている値。線が動かしていなければ null。別の文書の値は、同じ名前でも使わない。 */
export const movedValue = (moved: Moved | null, document: DocumentId, name: string): ParamValue | null =>
  moved?.document === document ? (moved.values.get(name) ?? null) : null;

/** 線が動かしているつまみ 1 つ。 */
export interface Lined {
  /** 手が持ったあとで、線に返す Command。 */
  resume: SentCommand;
  /** いま鳴っている値。 */
  value: number;
}

/** `at` は、持ち主 `owner` のつまみ `param` か。 */
function isKnob({ track, target }: MovingTarget, owner: Owner, param: KnobParam): boolean {
  if (target.type === "device_param") return target.device === owner && target.param === param;
  if (target.type === "macro") return macroKey(target.macro) === owner;
  return target.type === "send_level" && track !== "master" && sendKey(track, target.to) === owner;
}

/** 部品 `name` の、いま鳴っている値。線が動かしていない・手が上書きしているなら null。 */
function heardValue(moved: Moved | null, view: View, name: string): ParamValue | null {
  // 手が上書きしたことは、答えで先に分かる。知らせは、50 ms まで遅れる。
  const held = (view.playhead.overrides ?? []).some((own) => nameOf(own.track, own.target) === name);
  return held ? null : movedValue(moved, view.document, name);
}

/** {@link heardValue} のうち、数。 */
function heardNumber(moved: Moved | null, view: View, name: string): number | null {
  const value = heardValue(moved, view, name);
  return typeof value === "number" ? value : null;
}

/** デバイスの、選ぶパラメータの、いま鳴っている種類。 */
function heardKind(moved: Moved | null, view: View, device: DeviceId, param: ParamId): string | null {
  const at = moved?.targets.find(
    ({ target }) => target.type === "device_param" && target.device === device && target.param === param,
  );
  const value = at === undefined ? null : heardValue(moved, view, nameOf(at.track, at.target));
  return typeof value === "string" ? value : null;
}

function linedUnder(moved: Moved | null, view: View, owner: Owner, param: KnobParam): Lined | null {
  const at = moved?.targets.find((own) => isKnob(own, owner, param));
  if (moved === null || at === undefined) return null;
  const value = heardNumber(moved, view, nameOf(at.track, at.target));
  return value === null ? null : { resume: resumeAt(at), value };
}

/** 線が動かしている値の置き場。届くたびに画面全体を描き直さないよう、React の状態には入れない。 */
export interface MovingFeed {
  subscribe: (changed: () => void) => () => void;
  of: (document: DocumentId, name: string) => ParamValue | null;
  /** `view` を見ているとき、持ち主のつまみの、いま鳴っている値。線が動かしていない・手が上書きしているなら null。 */
  under: (view: View) => (owner: Owner, param: KnobParam) => Lined | null;
  /** `view` を見ているときの、部品 `name` の、いま鳴っている数。{@link MovingFeed.under} と同じ決まり。 */
  numberAt: (view: View) => (name: string) => number | null;
  /** デバイスの、選ぶパラメータの、いま鳴っている種類。同じ決まり。 */
  kindAt: (view: View) => (device: DeviceId, param: ParamId) => string | null;
  put: (change: MovingChange) => void;
}

export function createMovingFeed(): MovingFeed {
  let moved: Moved | null = null;
  const listeners = new Set<() => void>();
  return {
    subscribe(changed) {
      listeners.add(changed);
      return () => {
        listeners.delete(changed);
      };
    },
    of: (document, name) => movedValue(moved, document, name),
    under: (view) => (owner, param) => linedUnder(moved, view, owner, param),
    numberAt: (view) => (name) => heardNumber(moved, view, name),
    kindAt: (view) => (device, param) => heardKind(moved, view, device, param),
    put(change) {
      const next = received(moved, change);
      if (next === moved) return;
      moved = next;
      for (const changed of listeners) changed();
    },
  };
}
