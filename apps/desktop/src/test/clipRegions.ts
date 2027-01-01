// エンジンが作った、オーディオクリップの鳴る区間の答えの表と、画面の式の答えを同じ形にするもの。答え合わせだけに使い、アプリには入れない。
import { CLIP_REGIONS } from "../bindings/CLIP_REGIONS";
import type { ClipTime } from "../logic/clipPass";
import type { clipDrawing, clipRegions } from "../logic/clipWave";
import { hitsOf, NO_HITS, type Hits, type Lap } from "../logic/warpJoin";
import type { FrameSpan, SampleOutline } from "../types";
import { joinOf } from "./sampleRegions";

export { CLIP_REGIONS } from "../bindings/CLIP_REGIONS";

type Row = (typeof CLIP_REGIONS)[number];

const EXACT = "where the engine reads";

/** その音の打音の頭と、出力のレート。 */
export const hitsIn = (row: Row): Hits =>
  row.left_out > 0 ? asked(row) : { ...NO_HITS, onsets: row.onsets, output: row.output };

/** 入りきらない打音のある絵。どこに打音があるかは、1 つも言わない。 */
const outlineOf = (
  { start, end }: FrameSpan,
  [before, last]: readonly [number | null, number | null],
): SampleOutline => ({
  asset: 1,
  content: { bytes: 1, sha256: "a" },
  span: { start, end },
  points: [],
  onsets: [],
  onsets_left_out: 1,
  hit_before: before,
  last_hit: last,
});
/** 打音が入りきらない音で、ループの端を尋ねる前に知っていること。 */
export const unasked = ({ frames, output }: Row): Hits =>
  hitsOf(outlineOf({ start: 0, end: frames }, [null, null]), [], output);
/** 同じ音で、ループの範囲を尋ねた答えが届いたとき。 */
export function asked({ frames, output, loop, edges }: Row): Hits {
  const answers = loop && edges ? [outlineOf({ start: loop[0], end: loop[1] }, edges)] : [];
  return hitsOf(outlineOf({ start: 0, end: frames }, [null, null]), answers, output);
}

/** 折り返しに重ねるフレーム数と、そのあいだに読む長さ。 */
const lapped = (over: number, heard: number, dipped: boolean) => ({ over, heard: heard.toFixed(3), dipped });
const lapIn = ({ lap }: Row) => lap && lapped(typeof lap[0] === "number" ? lap[0] : 0, lap[1], lap[0] === "dip");
const lapFound = (lap: Lap | null | undefined, rate: number) =>
  lap ? lapped(Math.round(lap.over * rate), lap.heard, lap.dipped) : null;

/** エンジンが鳴らすもの。 */
export const played = (row: Row) => {
  const { audio, frames, rate, tempo, start, played: region, loop, join, slopes, beats, half } = row;
  return {
    audio,
    frames,
    rate,
    tempo,
    start,
    played: region,
    loop,
    // 重ねるものが無いループは、重ねる長さ 0。
    join: loop === null ? null : { dipped: joinOf(join).dipped, overlap: joinOf(join).overlap ?? 0 },
    lap: lapIn(row),
    sounds: slopes !== null,
    fades: "as long as the engine's",
    beats: beats === null ? null : beats.toFixed(6),
    half: half === null ? null : EXACT,
  };
};

/** 絵の切れるところ (フレーム) が、エンジンの読んでいるところか。 */
function placed(cut: number | null, half: number | null): string | number | null {
  if (cut === null || half === null) return cut;
  return Math.abs(cut - half) < 1e-3 ? EXACT : `off by ${cut - half}`;
}

/** 鳴らしきる拍の半分で終わるクリップ。くり返すクリップは、切れない。 */
export const halved = ({ beats, tempo }: Row): ClipTime => ({ length: (beats ?? 1) / 2, tempo });

/** 画面の式の答え。 */
export function pictured(
  row: Row,
  found: ReturnType<typeof clipRegions>,
  beats: number | null,
  /** 半分の拍で切ったときの絵。 */
  { cut }: Pick<ReturnType<typeof clipDrawing>, "cut">,
) {
  const { audio, frames, rate, output, tempo, slopes, loop, half } = row;
  // エンジンは、フェードを出力のフレームで数える。1 フレームに読む長さまでは、丸めの違い。
  const own = (2 ** ((audio.transpose + audio.fine / 100) / 12) * rate) / output;
  const { enabled = false, markers = [] } = audio.warp ?? {};
  const spans = markers.slice(1).map((next, index) => {
    const { frame, beat } = markers[index] ?? next;
    return ((next.frame - frame) / (next.beat - beat)) * (tempo / 60 / output);
  });
  const step = Math.max(1, own, ...(enabled ? spans : []));
  const [rise, fall] = slopes ?? [0, 0];
  const off = found === null ? [0, 0] : [found.rise - rise, found.fall - fall];
  // くり返すあいだ、終わりには着かない。
  const agree = off.slice(0, loop === null ? 2 : 1).every((one) => Math.abs(one) <= step);
  return {
    audio,
    frames,
    rate,
    tempo,
    start: found?.start ?? null,
    played: found?.played ?? null,
    loop: found?.loop ?? null,
    join: found?.join ?? null,
    lap: lapFound(found?.lap, output),
    sounds: found !== null,
    fades: agree ? "as long as the engine's" : `off by ${off.join(", ")}`,
    beats: beats === null ? null : beats.toFixed(6),
    half: placed(cut === null ? null : cut * frames, half),
  };
}

/** 件ごとの、マーカーと、Rust が読んだもとのテンポ。 */
export const OWN_TEMPOS = CLIP_REGIONS.map(({ audio, own_tempo: own, rate }) => ({
  own,
  markers: audio.warp?.markers ?? [],
  rate,
}));
