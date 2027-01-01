// クリップの音から推定したテンポ: 尋ねる順と、出す文字と、使う操作。React にも Tauri にも依存しない。
//
// 使い方 (`offers`) を決めるのはアプリ。画面は、選ばれた 1 つを、そのまま 1 つの操作にする。
import type { ClipTempo, NoTempo, Project, TempoOffer } from "../types";
import type { Composed, SentCommand } from "./action";
import { clipSoundOf, soundClipIn, type SoundClip } from "./clips";
import { tempoAtStart } from "./timed";
import type { WarpAt } from "./warpCommands";

/** 欲しい答え: どのクリップの、どの姿のものか。 */
export interface TempoWish {
  at: WarpAt;
  /** 使い方が当てにするもの ({@link tempoKey})。 */
  key: string;
}
export interface TempoAnswer {
  key: string;
  /** 断られたら null。 */
  tempo: ClipTempo | null;
}

/** 推定と使い方を決めるもの。これが同じなら、答えも同じ。 */
export function tempoKey(project: Project, clip: SoundClip): string {
  const { region, start, looping, loop_span, warp } = clip.audio;
  const placed = [clip.length_beats, clip.envelopes?.length, tempoAtStart(project)];
  return JSON.stringify([clip.id, clipSoundOf(project, clip), region, start, looping, loop_span, warp, placed]);
}

/** 尋ねるのは 1 つずつ。待つあいだに頼まれたものは、いちばん新しい 1 つだけを尋ねる。null なら、もう要らない。 */
export function createTempoAsker(
  ask: (at: WarpAt) => Promise<ClipTempo | null>,
  changed: (answer: TempoAnswer) => void,
): (wish: TempoWish | null) => void {
  let wanted: TempoWish | null = null;
  let running = false;
  const pump = async () => {
    if (running) return;
    running = true;
    for (let now = wanted; now !== null; now = wanted === now ? null : wanted) {
      // oxlint-disable-next-line no-await-in-loop -- 1 つずつ尋ねる
      const tempo = await ask(now.at).catch(() => null);
      if (wanted === now) changed({ key: now.key, tempo });
    }
    running = false;
  };
  return (wish) => {
    wanted = wish;
    void pump();
  };
}

/** 1 つの編集にまとめて使う。見ていた姿から変わっていたら、何も送らない: 人がいま変えたものを、古い答えで動かさない。 */
export const applyTempo = ({ at, key }: TempoWish, offer: TempoOffer): Composed => ({
  composed(project) {
    const found = soundClipIn(project, at.clip);
    if (found === null || tempoKey(project, found.clip) !== key) return [];
    const refs = { track: { id: at.track }, scene: { clip: at.clip } };
    const commands: SentCommand[] = [{ type: "clip_set_warp_tempo", ...refs, bpm: offer.bpm }];
    if (offer.first_frame !== undefined) commands.push({ type: "clip_set_start", ...refs, frame: offer.first_frame });
    if (offer.length_beats !== undefined)
      commands.push({ type: "clip_set_length", ...refs, beats: offer.length_beats });
    return commands;
  },
});

export const short = (value: number, digits: number) => String(Number(value.toFixed(digits)));

const WHY: Readonly<Record<NoTempo["reason"], string>> = {
  too_short: "短すぎて、比べられない",
  no_pulse: "くり返しが見つからない",
  soft: "打音がなく、ゆっくりふくらむだけ",
  torn: "2 つのテンポが、同じくらい合う",
  wandering: "テンポが動きすぎる",
};

/** テンポが分からないわけの文。 */
export const unknownText = (why: NoTempo): string => {
  const both = why.reason === "torn" ? ` (${short(why.one, 1)} と ${short(why.other, 1)})` : "";
  return `テンポは分からない: ${WHY[why.reason]}${both}`;
};

/** 聞こえたテンポの文。 */
export function tempoText({ estimate, sample_rate: rate }: ClipTempo): string {
  if (estimate.state === "unknown") return unknownText(estimate.why);
  const first =
    estimate.first_frame === undefined ? "1 拍めは分からない" : `1 拍め ${short(estimate.first_frame / rate, 3)} 秒`;
  return `聞こえたテンポ ${short(estimate.bpm, 1)} BPM${estimate.steady ? "" : " (ゆれる。平均)"}、${first}`;
}

/** 半分と倍と、名前に書いてあるテンポ。 */
export function tempoDetail({ estimate, named_bpm: named }: ClipTempo): string {
  const name = named === undefined ? [] : [`ファイルの名前では ${short(named, 2)} BPM`];
  const octaves =
    estimate.state === "known" ? [`半分は ${short(estimate.half, 1)}、倍は ${short(estimate.double, 1)} BPM`] : [];
  const bars = estimate.state === "unknown" ? ["区間の小節の数を書けば、曲のテンポについてくる"] : [];
  return [...name, ...octaves, ...bars].join("。");
}

/** もとのテンポを決めてあるクリップでは、聞こえたテンポは、その欄の説明に添えるだけ。 */
export const heardTitle = (title: string, tempo: ClipTempo | null): string =>
  tempo === null ? title : `${title}。${tempoText(tempo)}`;

/** 使うボタン。押すと何が変わり、何がそのままかも言う。 */
export function offerFace({ from, bpm, first_frame: first, length_beats: length }: TempoOffer) {
  const shown = `${short(bpm, from === "name" ? 2 : 1)} BPM`;
  const start = first === undefined ? "始まりはそのまま" : "1 拍めから鳴らす";
  const long = length === undefined ? "長さとループはそのまま" : `長さは ${length} 拍にする`;
  return {
    text: from === "name" ? `名前の ${shown} を使う` : `${shown} を使う`,
    title: `もとのテンポを ${shown} にする。${start}。${long}。取り消しは 1 回`,
  };
}
