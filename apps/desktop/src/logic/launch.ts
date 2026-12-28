// クリップの起動 (クオンタイズ、モード、空きスロット) を画面から変えるときの Command と、スロットの状態の読み方。DOM に依存しない。
import type {
  ClipSummary,
  ClipId,
  ClipLaunchSettings,
  EmptySlots,
  LaunchMode,
  LaunchQuantize,
  SlotPhase,
  SlotState,
  Track,
  TrackId,
  View,
} from "../types";
import type { ScreenCommand } from "./action";
import { takesNotes } from "./clips";
import { followWords } from "./follow";
import { tooltipOf } from "./keyHelp";
import type { ClipTarget } from "./rollDrag";

/** 起動が待つ境界の、画面での名前。 */
const QUANTIZE: Readonly<Record<LaunchQuantize, string>> = {
  none: "なし",
  quarter: "1/4",
  half: "1/2",
  bar: "1 小節",
  two_bars: "2 小節",
  four_bars: "4 小節",
  eight_bars: "8 小節",
};
export const QUANTIZE_LABELS = QUANTIZE;
export const QUANTIZES = ["none", "quarter", "half", "bar", "two_bars", "four_bars", "eight_bars"] as const;

/** クリップごとの境界。`song` は、上の帯の設定に従う。 */
export const CLIP_QUANTIZES = ["song", ...QUANTIZES] as const;
export type ClipQuantize = (typeof CLIP_QUANTIZES)[number];
export const CLIP_QUANTIZE_LABELS: Readonly<Record<ClipQuantize, string>> = { song: "曲と同じ", ...QUANTIZE };

export const MODES = ["trigger", "toggle"] as const;
export const MODE_LABELS: Readonly<Record<LaunchMode, string>> = { trigger: "頭から", toggle: "止める" };

export const EMPTY_SLOTS = ["stop", "leave"] as const;
export const EMPTY_SLOT_LABELS: Readonly<Record<EmptySlots, string>> = { stop: "止める", leave: "続ける" };

/** 起動と停止が待つ境界を選ぶ。 */
export const setQuantize = (quantize: LaunchQuantize): ScreenCommand => ({ type: "launch_set_quantize", quantize });

/** シーンの空きスロットの扱いを選ぶ。 */
export const setEmptySlots = (empty_slots: EmptySlots): ScreenCommand => ({
  type: "launch_set_empty_slots",
  empty_slots,
});

const at = ({ track, clip }: ClipTarget) => ({ track: { id: track }, scene: { clip } });

/** 鳴っているクリップをもう一度起動したときの動きを選ぶ。 */
export const setClipMode = (target: ClipTarget, mode: LaunchMode): ScreenCommand => ({
  type: "clip_set_launch_mode",
  ...at(target),
  mode,
});

/** このクリップだけの境界を選ぶ (`song` なら、曲の設定に従う)。 */
export const setClipQuantize = (target: ClipTarget, quantize: ClipQuantize): ScreenCommand => ({
  type: "clip_set_launch_quantize",
  ...at(target),
  quantize: quantize === "song" ? null : quantize,
});

export const clipQuantizeOf = (settings: ClipLaunchSettings): ClipQuantize => settings.quantize ?? "song";

/** トラックの、止まっていないスロット。何が鳴り、何を待っているかは、音声スレッドの報告から決まる (`view.playhead.slots`)。 */
export const activeSlots = (view: View, track: Track): SlotState[] =>
  (view.playhead.slots ?? []).filter((slot) => slot.track === track.id);

/** クリップの状態。止まっていれば null。鳴っているクリップを起動し直して待っているあいだは、待っているほうを見せる。 */
export function phaseOf(slots: readonly SlotState[], clip: ClipSummary | null): SlotPhase | null {
  const own = slots.filter((slot) => slot.clip === clip?.id);
  return (own.find((slot) => slot.phase === "queued") ?? own[0])?.phase ?? null;
}

/** クリップの入ったスロットの説明。`state` は、鳴っている・待っていることの言葉 (止まっていれば空)。 */
export const clipTitle = (track: Track, clip: ClipSummary, state: string): string =>
  [clip.name, state, followWords(track, clip), "クリックで起動して開く"].filter((words) => words !== "").join(" — ");

/** スロットの見た目 (CSS のクラス)。起動し直しを待っているクリップは、待っているあいだも鳴っている (`sounding`)。 */
export function slotClasses(slots: readonly SlotState[], clip: ClipSummary | null): string {
  const phase = phaseOf(slots, clip);
  if (phase === null) return "";
  const sounding = phase === "queued" && slots.some((slot) => slot.clip === clip?.id && slot.phase !== "queued");
  return sounding ? ` ${phase} sounding` : ` ${phase}`;
}

/** 鳴っているクリップの頭がある拍 (曲の上)。鳴っていないか、音声スレッドがまだ受け取っていなければ null。 */
export const originOf = (view: View, track: TrackId, clip: ClipId): number | null =>
  view.playhead.slots?.find((slot) => slot.track === track && slot.clip === clip && slot.phase !== "queued")?.origin ??
  null;

/**
 * 曲の拍 `beats` (折り返していなければ、いた拍: src/logic/playhead.ts の `Moment.unwrapped`) での、クリップの中の位置を、長さに対する割合 (0 以上 1 未満) で。
 * クリップの時計は、起動した拍 `origin` が 0。頭は、曲の頭より前 (負) にもある (ループで折り返すたびに、範囲の長さだけ前へ動く)。
 */
export function clipProgress(beats: number, origin: number, length: number): number {
  const within = (beats - origin) % length;
  return (within < 0 ? within + length : within) / length;
}

/** 割合を、CSS の % にする (小数 1 桁に切り捨てる。0.1 % 動くまでは、描き直さない)。 */
export const percent = (progress: number): string => `${(Math.floor(progress * 1000) / 10).toFixed(1)}%`;

/** 空のスロットの説明。止めるのは 1 度押すだけ、作るのはダブルクリックかキー (同じ押し方にしない)。 */
export function emptyTitle(track: Track, active: readonly SlotState[]): string {
  if (active.length > 0) return "クリックで停止 (次の境界で。もう一度でいますぐ)";
  return takesNotes(track)
    ? tooltipOf("clip_create")
    : "空のスロット (ダブルクリックか、矢印で選ぶと、下の欄で音声ファイルを選べます)";
}
