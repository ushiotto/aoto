// 画面が送る操作の形。対象 (トラック・シーン・クリップ・ノート・デバイス) は、ID でしか指せない。
import type { Stepped } from "./stepped";
import type { Command, Project, SongPosition, View } from "../types";
import type { Delivery } from "./outbox";
import { settingAction, type KnobAction } from "./knobAction";
import type { FreeParam } from "./sampler";

/**
 * 対象の指し方のうち、番号 (並びの中の位置) を除いたもの (`{ id }` / `{ clip }`)。指し方ではない、ただの数 (`mapping_set_range` の
 * `to`、省ける `macro_map` の `to`) と、曲の中の位置 (`signature_change_move` の `to`) は、そのまま。
 */
type ById<R> = [Exclude<R, number | null>] extends [never] ? R : [SongPosition] extends [R] ? R : Exclude<R, number>;

/** 対象を指す項目の名前。Command に対象の項目を足したら、ここにも足す (足さないと、番号でも指せてしまう)。 */
type TargetField =
  | "track"
  | "scene"
  | "note"
  | "device"
  | "pad"
  | "to"
  | "group"
  | "asset"
  | "mapping"
  | "lfo"
  | "source"
  | "rack"
  | "chain"
  | "first"
  | "last"
  | "to_track"
  | "to_scene";

/** マクロは、持ち主の中で ID で指す (`1.2` のような番号の組は、並びが変わると別のものを指す)。 */
type MacroById<R> = Extract<R, { id: unknown }>;

/** 対象の並び (`notes`)。「すべて」も指せない: 見ていないノート (だれかが足したばかりのもの) まで動く。 */
type ListedById<L> = L extends readonly (infer R)[] ? ById<R>[] : never;

/** パラメータの持ち主は、デバイスかパッド。パッドの中の `pad` も、ID で指す。 */
type HomeById<R> = R extends { pad: infer P } ? { pad: ById<P> } : Exclude<R, number>;

/** MIDI の割り当ての先と、エンベロープに戻すものは、中に対象の項目を持つ。 */
type Addressed<C> = {
  [K in keyof C]: K extends "notes"
    ? ListedById<C[K]>
    : K extends "macro"
      ? MacroById<C[K]>
      : K extends "device"
        ? HomeById<C[K]>
        : K extends TargetField
          ? ById<C[K]>
          : K extends "target" | "scope"
            ? AddressedEach<C[K]>
            : C[K];
};
type AddressedEach<C> = C extends unknown ? Addressed<C> : never;

/**
 * 画面が組み立ててよい Command。生成された `Command` と同じ形で、対象を番号で指す書き方だけがない:
 * 番号は、CLI や Undo で並びが変わると別のものを指すので、画面からは `{ track: 2 }` と書いても型が通らない。
 * CLI から来た依頼 (番号で指していてよい) を読む側は、`Command` のまま扱う (src/logic/cli.ts)。
 *
 * 画面から送るものすべて。部品やキーが直に作ってよいのは、そのうちの {@link ScreenCommand}。
 */
export type SentCommand = Command extends infer C ? (C extends Command ? Addressed<C> : never) : never;

/** オーディオクリップの値を書き換える Command。どの音の値かを言えないので、部品は作れない: {@link KnobAction} だけが作る。 */
type ClipValues = "clip_set_region" | "clip_set_start" | "clip_set_loop" | "clip_set_sound";
/** サンプラーの音の中の場所も、同じ: どの音の場所かを言えないので、{@link KnobAction} だけが作る。 */
type Placeless<C> = C extends { type: "device_set_param" } ? Omit<C, "param"> & { param: FreeParam } : C;
/** {@link Intent} が作ってよい Command。 */
export type IntentCommand = Placeless<Exclude<SentCommand, { type: ClipValues }>>;

/**
 * いまの値から決まる Command: 1 刻み動かす・裏返す、または、触っていない値も一緒に運ぶ (範囲の両端、拍子の分子と分母)。描いたときの値で
 * 作ると、答えを待つあいだの Undo や CLI の変更を打ち消すので、部品は作れない: 送る直前の中身を受け取る {@link Intent} だけが作る。
 */
type FromNow =
  | "mapping_set_source"
  | "tempo_set"
  | "time_signature_set"
  | "signature_change_set"
  | "loop_set"
  | "loop_set_enabled"
  | "punch_set"
  | "punch_set_enabled"
  | "metronome_set_enabled"
  | "metronome_set_level"
  | "count_in_set"
  | "master_set_volume"
  | "track_set_mix"
  | "track_set_mute"
  | "track_set_solo"
  | "track_set_arm"
  | "track_set_monitor"
  | "send_set_pre"
  | "rack_chain_set_mute"
  | "rack_set_bypass"
  | "device_set_bypass"
  | "device_move"
  | "scene_insert"
  | "scene_move"
  | "track_move"
  | "device_insert"
  | "clip_set_length"
  | "clip_set_loop_enabled"
  | "clip_set_warp"
  | "warp_marker_add"
  | "warp_marker_move"
  | "warp_marker_remove"
  | "clip_set_follow"
  | "scene_set_follow"
  | "mapping_set_range";
/** 部品やキーが、そのまま渡してよい Command。 */
export type ScreenCommand = Exclude<IntentCommand, { type: FromNow }>;

/**
 * いまの値から決まる操作 (「テンポを 1 上げる」「Gain を 3 dB 下げる」)。送る直前の中身を受け取って Command を作る。
 * 対象がもう無ければ null (何も送らない)。
 *
 * 続けて押したとき、2 つめは「1 つめが通ったあとの値」から作る (src/logic/outbox.ts)。押した瞬間の画面の値で
 * 作ってしまうと、答えを待つあいだの連打が、同じ値を何度も送るだけになる (120 で ＋ を 3 回 → 121, 121, 121)。
 */
export type Intent = (project: Project) => IntentCommand | null;

/** 1 回の操作で一緒に送る Command。1 つの依頼 (`batch`) になる: どれかだけが通ることも、Undo が何回にも分かれることもない。 */
export interface Together {
  together: readonly ScreenCommand[];
}

/**
 * いまの中身から、いくつかの Command を作ってまとめて送る操作 ({@link Intent} の {@link Together} 版)。空なら、何も送らない。
 * クリップの音の場所も書けるので、作る側が、見ていた音のままかを、送る直前の中身で確かめる。
 */
export interface Composed {
  composed: (project: Project) => readonly SentCommand[];
}

/**
 * 確かめたうえで送る操作。確かめたもの (一緒に消える中身) が、送る直前には変わっていたら、送らずに `changed` を呼ぶ:
 * 確かめ直す (何を当てにしているかは src/logic/premise.ts)。
 */
export interface Confirmed extends Ends {
  confirmed: ScreenCommand;
  changed: () => void;
}

/**
 * これだけで Undo の 1 段になる操作: 離したときに 1 つだけ送るドラッグ、点を消す。直前に同じものを動かしていても (矢印、もう 1 度のドラッグ)、
 * まとめない。
 */
export interface Alone extends Ends {
  alone: ScreenCommand | Intent;
}
/** 送ったことと、その行く末を、待っているところに知らせる。 */
export interface Ends {
  /** 押した。送るのは、前の依頼の答えのあとかもしれない。 */
  asked?: () => void;
  /** `command` を、中身が `project` のときに送る。押したときの試し (することがあるか) では、呼ばれない。 */
  sent?: (project: Project, command: SentCommand) => void;
  /** 通って、`view` が画面に出た。 */
  passed?: (view: View) => void;
  /** 通らなかった。`sent` なら、断られたか、行く末が分からない。違えば、送らなかった。 */
  refused?: (sent: boolean) => void;
}
/** 行く末が決まった。 */
export const told = ({ passed, refused }: Ends, delivery: Delivery): void => {
  if (delivery.sent && delivery.outcome.ok) passed?.(delivery.outcome.view);
  else refused?.(delivery.sent);
};

/**
 * 続けて動かすと Undo の 1 段にまとまる操作のうち、選んだものを動かすもの。選択 `within` が替わったら、同じものを動かしていても、段を分ける。
 */
export interface Steps extends Ends {
  steps: Intent;
  within: object;
}

/** {@link Intent} のうち、することが無いときに、わけがあれば下の帯で言うもの。わけも、送る直前の中身で決める。 */
export interface Explained extends Ends {
  explained: Intent;
  /** できないわけ。言うことが無ければ (端にいる、対象がもう無い) null。 */
  refusal: (project: Project) => string | null;
}

/** 画面の操作 1 つ: 値の決まった Command か、いまの値から決まる {@link Intent} か、つまみの値を決める {@link KnobAction} か、まとめて送る {@link Together} か {@link Composed} か、{@link Alone} か、{@link Steps} か、{@link Stepped} か、{@link Explained} か、{@link Confirmed}。 */
export type Action =
  ScreenCommand | KnobAction | Intent | Stepped | Together | Composed | Alone | Steps | Explained | Confirmed;

/** 操作の行く末を待っているところ。 */
export const endsOf = (action: Action): Ends =>
  "alone" in action || "steps" in action || "confirmed" in action || "explained" in action ? action : {};

/** いまの中身から作る操作か ({@link Intent})。ほかは、押したときに見ていたものを当てにしている。 */
export const isFromNow = (action: Action): boolean =>
  typeof action === "function" ||
  "steps" in action ||
  "stepped" in action ||
  "composed" in action ||
  "explained" in action ||
  ("alone" in action && typeof action.alone === "function");

/** 動かしている選択 ({@link Steps})。 */
export const withinOf = (action: Action): object | undefined => ("steps" in action ? action.within : undefined);

/** `project` に対して、その操作が送る Command。無ければ空。 */
export function commandsOf(action: Action, project: Project): readonly SentCommand[] {
  if (typeof action === "function") {
    const command = action(project);
    return command === null ? [] : [command];
  }
  if ("held" in action) return settingAction(action, project) ?? [];
  if ("confirmed" in action) return [action.confirmed];
  if ("composed" in action) return action.composed(project);
  if ("alone" in action) return commandsOf(action.alone, project);
  if ("steps" in action) return commandsOf(action.steps, project);
  if ("stepped" in action) return commandsOf(action.stepped, project);
  if ("explained" in action) return commandsOf(action.explained, project);
  return "together" in action ? action.together : [action];
}

/** `project` に対してその操作をできないわけ ({@link Explained})。言うことが無ければ null。 */
export function refusedBy(action: Action, project: Project): { refused: string } | null {
  const why = "explained" in action ? action.refusal(project) : null;
  return why === null ? null : { refused: why };
}
