// 次に押したもの (指でも、キーでも) が、誰に届くか。答えは、いつも 1 つ: 部品そのもの (編集)、LFO かマクロの Map、
// MIDI の割り当て、誰でもない。
// 画面に 1 つだけ置く (src/hooks/usePresses.ts)。MIDI の待ちは CLI も始めるので、開いている欄ではなく、アプリの状態から知る。
// React にも DOM にも依存しない。
import type { LfoId, MacroId } from "../types";

/** 「Map」: 押したつまみを、これの先にする。 */
export type Mapped = { kind: "lfo"; lfo: LfoId } | { kind: "macro"; macro: MacroId };
export type Picker = Mapped["kind"] | "midi";

export type Mode =
  | { kind: "edit" }
  | Mapped
  /** 押したものに割り当てる。`number` は、アプリが待っている番号 (まだ何も選んでいなければ null)。`started` は、画面で始めたか。 */
  | { kind: "midi"; number: number | null; started: boolean }
  /** 待ちをやめる依頼の答えを待っている。押しても、誰にも届かない。`next` は、やめたあとに始める Map。 */
  | { kind: "ending"; next: Mapped | null };

/** 押したものの名前 (`data-map`)。割り当ての先でない部品なら null。 */
export type PartName = string | null;

export interface Owning {
  mode: Mode;
  /** Map で選べる部品。 */
  names: ReadonlySet<string>;
  /** いまのものを始めたために終わった、ほかのもの。 */
  ended: Picker | null;
  /** MIDI の割り当ての欄が出ているか (出ていなければ、下の帯に、することと、やめるボタンを出す)。 */
  panel: boolean;
}

/** 押し下げた 1 回。だれのものかは、ここで決まり、放すまで替わらない。 */
export interface Press {
  name: PartName;
  /** 部品には届けない。 */
  taken: boolean;
  turn: number;
}

export interface PressOwner {
  now: () => Owning;
  subscribe: (changed: () => void) => () => void;
  /** 待ちのやめ方をつなぐ。`own` は、この画面が頼んだ待ちだけ、`any` は、いま待っているもの。戻り値を呼ぶと、はじめに戻す。 */
  connect: (stopWaiting: (whose: "own" | "any") => Promise<void>) => () => void;
  /** アプリの待ちの番号。待っていなければ null。 */
  waiting: (number: number | null) => void;
  startMap: (map: Mapped) => void;
  startMidi: () => void;
  /** いまのものを終える (Escape、終えるボタン)。 */
  stop: () => void;
  /** `kind` の Map が、続けられなくなった (LFO やマクロが消えた、欄を閉じた)。ほかのものの番なら、何もしない。 */
  leaveMap: (kind: Mapped["kind"]) => void;
  offer: (names: Owning["names"]) => void;
  /** 割り当ての欄が出た。戻り値を呼ぶと、閉じた: 画面で始めた割り当ては、そこで終える。 */
  showPanel: () => () => void;
  /** 部品を押し下げた。 */
  press: (name: PartName) => Press;
  /** 押し下げたものを放した。選ぶなら、選ぶもの。押しているあいだに、始めた・終えたなら null (誰にも届かない)。 */
  choice: (press: Press) => { by: Picker; name: string } | null;
  /** 押したままのキーの繰り返しを、効かせてよいか: 押し下げたときから、だれのものかが替わっていないか。 */
  holds: (held: Press, now: PartName) => boolean;
}

/** まだつないでいないときの、待ちのやめ方。 */
const nothingWaits = (_whose: "own" | "any"): Promise<void> => Promise.resolve();
const EDIT: Mode = { kind: "edit" };
const NONE: ReadonlySet<string> = new Set();

/** Map のあいだなら、それ。 */
export const mapOf = (mode: Mode): Mapped | null => (mode.kind === "lfo" || mode.kind === "macro" ? mode : null);
/** 始めることにした Map (MIDI の割り当てが終わるのを、待っているあいだも)。 */
export const askedOf = (mode: Mode): Mapped | null => (mode.kind === "ending" ? mode.next : mapOf(mode));

export function createPressOwner(): PressOwner {
  let now: Owning = { mode: EDIT, names: NONE, ended: null, panel: false };
  /** 始めるか終えるかするたびに、1 進む。 */
  let turn = 0;
  let waited: number | null = null;
  let stopWaiting = nothingWaits;
  const listeners = new Set<() => void>();
  const become = (change: Partial<Owning>) => {
    now = { ...now, ...change };
    for (const listener of Array.from(listeners)) listener();
  };
  const turnTo = (mode: Mode, ended: Picker | null = null) => {
    turn += 1;
    become({ mode, ended, names: NONE });
  };
  /** 待ちをやめさせ、答えを待ってから次へ。断られたら、待ちは続いているので、MIDI のまま。 */
  const end = async (whose: "own" | "any", next: Mapped | null) => {
    turnTo({ kind: "ending", next });
    const mine = turn;
    try {
      await stopWaiting(whose);
    } catch {
      // 頼めなかった: やめられたかは、いま知っている待ちで決める (下)。誰にも届かないままにはしない。
    }
    if (turn !== mine) return;
    if (waited !== null) turnTo({ kind: "midi", number: waited, started: false }, next?.kind ?? null);
    else if (next === null) turnTo(EDIT);
    else turnTo(next, "midi");
  };
  const marks = (name: PartName): name is string => {
    if (name === null || now.mode.kind === "edit") return false;
    return mapOf(now.mode) === null || now.names.has(name);
  };
  return {
    now: () => now,
    subscribe(changed) {
      listeners.add(changed);
      return () => {
        listeners.delete(changed);
      };
    },
    connect(stop) {
      stopWaiting = stop;
      return () => {
        stopWaiting = nothingWaits;
        waited = null;
        turnTo(EDIT);
      };
    },
    waiting(number) {
      if (number === waited) return;
      waited = number;
      const { mode } = now;
      // やめる依頼の答えを待っているあいだは、答えが届いてから決める (この画面が頼んだ待ちの番号が、遅れて届くこともある)。
      if (mode.kind === "ending") return;
      if (mode.kind === "midi" && (number !== null || mode.started)) become({ mode: { ...mode, number } });
      else if (number !== null) turnTo({ kind: "midi", number, started: false }, mapOf(mode)?.kind ?? null);
      else if (mode.kind === "midi") turnTo(EDIT);
    },
    startMap(map) {
      const before = mapOf(now.mode)?.kind ?? null;
      if (now.mode.kind === "midi") void end("any", map);
      else if (now.mode.kind === "ending") become({ mode: { kind: "ending", next: map } });
      else turnTo(map, before === map.kind ? null : before);
    },
    startMidi() {
      turnTo({ kind: "midi", number: waited, started: true }, mapOf(now.mode)?.kind ?? null);
    },
    stop() {
      const { mode } = now;
      if (mode.kind === "midi") void end(mode.started ? "own" : "any", null);
      else if (mode.kind === "ending") become({ mode: { kind: "ending", next: null } });
      else if (mapOf(mode) !== null) turnTo(EDIT);
    },
    leaveMap(kind) {
      const { mode } = now;
      if (mode.kind === kind) turnTo(EDIT);
      else if (mode.kind === "ending" && mode.next?.kind === kind) become({ mode: { kind: "ending", next: null } });
    },
    offer(names) {
      if (mapOf(now.mode) !== null) become({ names });
    },
    showPanel() {
      become({ panel: true });
      return () => {
        become({ panel: false });
        if (now.mode.kind === "midi" && now.mode.started) void end("own", null);
      };
    },
    press: (name) => ({ name, taken: marks(name), turn }),
    choice({ name, taken, turn: began }) {
      const { kind } = now.mode;
      return taken && name !== null && began === turn && kind !== "edit" && kind !== "ending"
        ? { by: kind, name }
        : null;
    },
    holds: (held, name) => held.turn === turn || !(held.taken || marks(name)),
  };
}

const ENDED: Readonly<Record<Picker, string>> = {
  midi: "MIDI の割り当ては終えた。",
  lfo: "LFO の Map は終えた。",
  macro: "マクロの Map は終えた。",
};
/** `who` を始めたために終わったもののことわり。なければ空。 */
export const endedText = ({ mode, ended }: Owning, who: Picker): string =>
  mode.kind === who && ended !== null ? ENDED[ended] : "";
