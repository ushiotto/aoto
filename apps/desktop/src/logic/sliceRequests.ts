// クリップを切り分ける依頼と、一部を聞く依頼の組み立て。尋ねる (`dry_run`) のと聞くのは、何も変えない。
import type { Asset, Clip, ClipId, FrameSpan, SliceBy, Track, View } from "../types";
import type { Intent } from "./action";
import { contentOf, type SoundClip } from "./clips";
import { clipRegions } from "./clipWave";
import { believedOf, expecting, type PartHearRequest, type SliceAskRequest } from "./request";
import { stated, type Stated } from "./premiseFiles";
import { cutBy, isCurrent, type SliceLines } from "./sliceLines";
import { slotIds, slotOf } from "./slots";
import { tempoAtStart } from "./timed";

/** 曲に置いたクリップには、シーンがないので、切れない。 */
export const canSlice = ({ project }: View, clip: Clip): boolean => slotOf(project, clip.id) !== null;

/** パッドにはフェードを置くところがない: 切れないわけと、どうすれば切れるか。フェードがなければ null。 */
export function fadesInWay({ audio }: SoundClip): string | null {
  const fades = [
    { label: "Fade In", ms: audio.fade_in_ms },
    { label: "Fade Out", ms: audio.fade_out_ms },
  ].filter(({ ms }) => ms > 0);
  if (fades.length === 0) return null;
  return `フェードのあるクリップは切れません。${fades.map(({ label }) => label).join(" と ")} を 0 ms にしてください`;
}

/** 鳴り始めだけで切る頼み方: いつも切れるところだけが、線になる。 */
export const byStart = ({ project }: View, clip: SoundClip, { source }: Asset): SliceBy => ({
  type: "at",
  frames: [clipRegions(clip.audio, source, tempoAtStart(project))?.start ?? 0],
});

/** 切れるところと、切れ目を尋ねる。クリップがもうスロットに無ければ null。 */
export function askSlices(view: View, clip: ClipId, by: SliceBy): SliceAskRequest | null {
  const slot = slotOf(view.project, clip);
  if (slot === null) return null;
  return { op: "clip_slice", order: { ...slotIds(slot), by, dry_run: true }, expected_document: view.document };
}

/** 見せてある線 `held` のとおりに切る。`now` のクリップが、線を引いたときのものでないか、中身がまだ分からなければ null。 */
export function cutSlices(held: SliceLines, seen: View, now: View): Stated | null {
  const slot = slotOf(now.project, held.clip);
  if (slot === null || contentOf(now.project, held.clip) === null || !isCurrent(held, now)) return null;
  const order = { ...slotIds(slot), by: cutBy(held, now.project) };
  return stated({ op: "clip_slice", order, ...expecting(believedOf(now)) }, seen, now);
}

/** クリップの音の `part` を、そのまま聞く。 */
export function hearPart(view: View, clip: ClipId, { start, end }: FrameSpan, over: boolean): PartHearRequest | null {
  const slot = slotOf(view.project, clip);
  return slot && { op: "clip_hear", ...slotIds(slot), start, end, over, expected_document: view.document };
}

/** もとのトラックをミュートする。もうしてあるか、無ければ、何も送らない。 */
export const muteOriginal =
  (track: Track): Intent =>
  ({ tracks }) => {
    const strip = tracks.find(({ id }) => id === track.id)?.strip;
    return strip === undefined || strip.muted ? null : { type: "track_set_mute", track: { id: track.id }, muted: true };
  };
