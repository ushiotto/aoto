// バウンスの欄で選んだことと、それから作る依頼 (`aoto --live bounce` と同じもの)。React にも Tauri にも依存しない。
import type { BounceOrder, BounceWhat, Job, SceneId, Track, TrackId, View } from "../types";
import { BOUNCE_LIMITS } from "../parameters";
import { clipsOf, hasClips } from "./clips";
import { formatLength } from "./exportReport";
import { RATES } from "./exportOrder";
import { stated, type Stated } from "./premiseFiles";
import { believedOf, expecting } from "./request";
import { chosenSlot, slotsOf, type Chosen } from "./slots";
import { msFor, msTo, tempoOf } from "./songTempo";

/** `output` は、起動中のアプリの出力と同じ (依頼には書かず、アプリが決める)。 */
export const BOUNCE_RATES = ["output", ...RATES] as const;
export type BounceRate = (typeof BOUNCE_RATES)[number];

/** 1 周の終わりの余韻を頭に重ねるとき、はじめに勧める周の数: 前の 3 周の余韻が重なる。 */
const SETTLED_TURNS = 4;

export interface BounceChoices {
  what: BounceWhat["type"];
  /** 書くクリップのシーン。null なら、書けるクリップがない。 */
  scene: SceneId | null;
  turns: number;
  settled: boolean;
  replace: boolean;
  rate: BounceRate;
}

/** 書けるクリップ 1 つ。 */
export interface Bounceable {
  scene: SceneId;
  name: string;
  beats: number;
}

export const bounceable = (track: Track, { project }: View): Bounceable[] =>
  slotsOf(track, project.scenes).flatMap(({ scene, clip, number }) =>
    clip === null ? [] : [{ scene: scene.id, name: `${number} ${clip.name}`, beats: clip.length_beats }],
  );

const songOf = ({ song }: Track) => song?.list ?? [];

/** バウンスできるトラックか。リターンとグループの音は、ほかのトラックから来る。 */
export const canBounce = (track: Track): boolean => hasClips(track);

/** 欄を開いたときの案。開いている画面のもので、それが空なら、もう片方。レートだけは、前に選んだものを残す。 */
export function firstBounce(
  track: Track,
  view: View,
  on: { song: boolean; selected: Chosen | null; rate: BounceRate },
): BounceChoices {
  const clips = bounceable(track, view);
  const slot = chosenSlot(on.selected);
  const own = clips.find(({ scene }) => slot?.track === track.id && scene === slot.scene) ?? clips[0];
  const isSong = on.song ? songOf(track).length > 0 || own === undefined : own === undefined;
  return {
    what: isSong ? "song" : "clip",
    scene: own?.scene ?? null,
    turns: 1,
    settled: false,
    replace: false,
    rate: on.rate,
  };
}

/** 選び直したもの。前の周の余韻を重ねるのに、1 周では、重なるものがない。 */
export const rechosen = (now: BounceChoices, change: Partial<BounceChoices>): BounceChoices => {
  const next = { ...now, ...change };
  return change.settled === true && next.turns === 1 ? { ...next, turns: SETTLED_TURNS } : next;
};

/** 欄に打った周の数。1 から上限 (`aoto bounce --turns` と同じ) までの整数でなければ null。 */
export function parseTurns(typed: string): number | null {
  const text = typed.trim();
  const turns = /^\d+$/u.test(text) ? Number(text) : 0;
  return turns >= 1 && turns <= BOUNCE_LIMITS.turns ? turns : null;
}

/** 書くものの長さ (`8 拍 · 0:04.0`)。曲の終わりの余韻の長さは、鳴らすまで分からない。書くものがなければ null。 */
export function bounceLength(choices: BounceChoices, track: Track, view: View): string | null {
  const tempo = tempoOf(view.project);
  // クリップは曲に置かれていないので、曲の頭のテンポで鳴らす。
  const said = (beats: number, ms = msFor(tempo, 0, beats)) =>
    `${Number(beats.toFixed(3))} 拍 · ${formatLength(ms / 1000)}`;
  if (choices.what === "song") {
    const end = Math.max(0, ...songOf(track).map((own) => own.end));
    return end === 0 ? null : `曲の頭から ${said(end, msTo(tempo, end))} + 余韻`;
  }
  const own = bounceable(track, view).find(({ scene }) => scene === choices.scene);
  if (own === undefined) return null;
  return choices.settled
    ? `${said(own.beats)} (${choices.turns} 周鳴らして、最後の 1 周を書く)`
    : said(own.beats * choices.turns);
}

/** 始められない理由。無ければ null (ほかのことは、アプリが確かめる)。 */
export function bounceUnready(choices: BounceChoices, track: Track, job: Job | null): string | null {
  if (job !== null) return "ほかの仕事が進んでいます。終わるのを待つか、やめてから始めてください";
  if (choices.what === "song" && songOf(track).length === 0)
    return "このトラックは、曲に何も置いていません。クリップを曲に置くか、クリップを選んでください";
  if (choices.what === "clip" && clipsOf(track) === null) return "このトラックのクリップを、まだ読んでいます";
  if (choices.what === "clip" && choices.scene === null) return "このトラックに、クリップがありません";
  return null;
}

/** 選んだことを、注文にする。書くクリップがなければ null。 */
export function bounceOrder(track: TrackId, choices: BounceChoices): BounceOrder | null {
  const { scene, turns, settled, replace, rate } = choices;
  if (choices.what === "clip" && scene === null) return null;
  const what: BounceWhat =
    choices.what === "song" || scene === null
      ? { type: "song" }
      : { type: "clip", scene: { id: scene }, turns, settled };
  return { track: { id: track }, what, replace, ...(rate !== "output" && { sample_rate: Number(rate) }) };
}

/** 注文を、依頼にする。`seen` は、選んだときに見ていた表示、`now` は、送る直前に読んだもの。 */
export const bounceRequest = (order: BounceOrder, seen: View, now: View): Stated | null =>
  stated({ op: "bounce", order, ...expecting(believedOf(now)) }, seen, now);
