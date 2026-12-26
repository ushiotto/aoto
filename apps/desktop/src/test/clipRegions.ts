// エンジンが作った、オーディオクリップの鳴る区間の答えの表と、画面の式の答えを同じ形にするもの。答え合わせだけに使い、アプリには入れない。
import type { CLIP_REGIONS } from "../bindings/CLIP_REGIONS";
import type { clipRegions } from "../logic/clipWave";
import { joinOf } from "./sampleRegions";

export { CLIP_REGIONS } from "../bindings/CLIP_REGIONS";

type Row = (typeof CLIP_REGIONS)[number];

/** エンジンが鳴らすもの。 */
export const played = ({ audio, frames, rate, start, played: region, loop, join, slopes, beats }: Row) => ({
  audio,
  frames,
  rate,
  start,
  played: region,
  loop,
  // 重ねるものが無いループは、重ねる長さ 0。
  join: loop === null ? null : { dipped: joinOf(join).dipped, overlap: joinOf(join).overlap ?? 0 },
  sounds: slopes !== null,
  fades: "as long as the engine's",
  beats: beats === null ? null : beats.toFixed(6),
});

/** 画面の式の答え。 */
export function pictured(row: Row, found: ReturnType<typeof clipRegions>, beats: number | null) {
  const { audio, frames, rate, slopes, loop } = row;
  // エンジン (この表では、ファイルと同じレート) は、フェードを出力のフレームで数える。1 フレームに読む長さまでは、丸めの違い。
  const step = Math.max(1, 2 ** ((audio.transpose + audio.fine / 100) / 12));
  const [rise, fall] = slopes ?? [0, 0];
  const off = found === null ? [0, 0] : [found.rise - rise, found.fall - fall];
  // くり返すあいだ、終わりには着かない。
  const agree = off.slice(0, loop === null ? 2 : 1).every((one) => Math.abs(one) <= step);
  return {
    audio,
    frames,
    rate,
    start: found?.start ?? null,
    played: found?.played ?? null,
    loop: found?.loop ?? null,
    join: found?.join ?? null,
    sounds: found !== null,
    fades: agree ? "as long as the engine's" : `off by ${off.join(", ")}`,
    beats: beats === null ? null : beats.toFixed(6),
  };
}
