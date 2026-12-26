// 画面が送る操作の形。対象 (トラック・シーン・クリップ・ノート・デバイス) は、ID でしか指せない。
import type { Command, Project } from "../types";

/**
 * 対象の指し方のうち、番号 (並びの中の位置) を除いたもの (`{ id }` / `{ clip }`)。指し方ではない、ただの数 (`mapping_set_range` の
 * `to`) は、そのまま。
 */
type ById<R> = [Exclude<R, number>] extends [never] ? R : Exclude<R, number>;

/** 対象を指す項目の名前。Command に対象の項目を足したら、ここにも足す (足さないと、番号でも指せてしまう)。 */
type TargetField = "track" | "scene" | "note" | "device" | "to" | "group" | "asset" | "mapping" | "source";

/** MIDI の割り当ての先は、中に対象の項目を持つ。 */
type Addressed<C> = {
  [K in keyof C]: K extends TargetField ? ById<C[K]> : K extends "target" ? AddressedEach<C[K]> : C[K];
};
type AddressedEach<C> = C extends unknown ? { [K in keyof C]: K extends TargetField ? ById<C[K]> : C[K] } : never;

/**
 * 画面が組み立ててよい Command。生成された `Command` と同じ形で、対象を番号で指す書き方だけがない:
 * 番号は、CLI や Undo で並びが変わると別のものを指すので、画面からは `{ track: 2 }` と書いても型が通らない。
 * CLI から来た依頼 (番号で指していてよい) を読む側は、`Command` のまま扱う (src/logic/cli.ts)。
 */
export type ScreenCommand = Command extends infer C ? (C extends Command ? Addressed<C> : never) : never;

/**
 * いまの値から決まる操作 (「テンポを 1 上げる」「Gain を 3 dB 下げる」)。送る直前の中身を受け取って Command を作る。
 * 対象がもう無ければ null (何も送らない)。
 *
 * 続けて押したとき、2 つめは「1 つめが通ったあとの値」から作る (src/logic/outbox.ts)。押した瞬間の画面の値で
 * 作ってしまうと、答えを待つあいだの連打が、同じ値を何度も送るだけになる (120 で ＋ を 3 回 → 121, 121, 121)。
 */
export type Intent = (project: Project) => ScreenCommand | null;

/** 1 回の操作で一緒に送る Command。1 つの依頼 (`batch`) になる: どれかだけが通ることも、Undo が何回にも分かれることもない。 */
export interface Together {
  together: readonly ScreenCommand[];
}

/**
 * 確かめたうえで送る操作。確かめたもの (一緒に消える中身) が、送る直前には変わっていたら、送らずに `changed` を呼ぶ:
 * 確かめ直す (何を当てにしているかは src/logic/premise.ts)。
 */
export interface Confirmed {
  confirmed: ScreenCommand;
  changed: () => void;
}

/** 画面の操作 1 つ: 値の決まった Command か、いまの値から決まる {@link Intent} か、まとめて送る {@link Together} か、{@link Confirmed}。 */
export type Action = ScreenCommand | Intent | Together | Confirmed;

/** `project` に対して、その操作が送る Command。無ければ空。 */
export function commandsOf(action: Action, project: Project): readonly ScreenCommand[] {
  if (typeof action === "function") {
    const command = action(project);
    return command === null ? [] : [command];
  }
  if ("confirmed" in action) return [action.confirmed];
  return "together" in action ? action.together : [action];
}
