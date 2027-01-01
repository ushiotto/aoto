// MIDI の割り当ての先と出どころ、エンベロープの先と点の、CLI の書き方 (crates/aoto-core/src/mapping.rs)。画面では、部品が名乗る名前にも使う。
import type {
  DeviceId,
  EnvelopePoint,
  EnvelopeTarget,
  Host,
  MacroRef,
  MapSource,
  MapTarget,
  Ref,
  SceneId,
  TrackId,
} from "../types";
import { sentBy } from "./mapControl";
import { shapeWord } from "./pointShape";

/** 割り当ての先。番号でも ID でも指せる (CLI から来たもの)。 */
export type AnyTarget = MapTarget<Ref<TrackId>, Ref<DeviceId>, Ref<SceneId>, MacroRef>;

const refText = (ref: Host<Ref<number>>): string => (typeof ref === "object" ? `id:${ref.id}` : String(ref));

/** `1.2` か `id:30`。 */
const macroText = (macro: MacroRef): string =>
  "id" in macro ? refText(macro) : `${refText(macro.rack)}.${refText(macro.macro)}`;

/** `device_param/id:7/id:12/cutoff_hz` のような、割り当ての先の書き方。 */
export function targetText(target: AnyTarget): string {
  switch (target.type) {
    case "device_param":
      return [target.type, refText(target.track), refText(target.device), target.param].join("/");
    case "track_mix":
      return [target.type, refText(target.track), target.param].join("/");
    case "send_level":
      return [target.type, refText(target.track), refText(target.to)].join("/");
    case "macro":
      return [target.type, refText(target.track), macroText(target.macro)].join("/");
    case "clip_launch":
      return [target.type, refText(target.track), refText(target.scene)].join("/");
    case "scene_launch":
      return [target.type, refText(target.scene)].join("/");
    case "track_stop":
    case "track_arm":
    case "track_mute":
    case "track_solo":
    case "track_off":
      return [target.type, refText(target.track)].join("/");
    case "master_volume":
    case "play_stop":
    case "transport_start":
    case "transport_stop":
      return target.type;
    default:
      return target satisfies never;
  }
}

/** `device_param/id:12/cutoff_hz` のような、エンベロープの先の書き方 (トラックは、いつもクリップのあるトラックなので、書かない)。 */
export function envelopeText(target: EnvelopeTarget<Ref<DeviceId>, Ref<TrackId>, MacroRef>): string {
  switch (target.type) {
    case "device_param":
      return [target.type, refText(target.device), target.param].join("/");
    case "track_mix":
      return [target.type, target.param].join("/");
    case "send_level":
      return [target.type, refText(target.to)].join("/");
    case "macro":
      return [target.type, macroText(target.macro)].join("/");
    default:
      return target satisfies never;
  }
}

/** エンベロープの点 1 つ。`2.5:8000:hold`。曲がった線は、形のところが数 (`0:200:0.5`)。 */
export const pointText = ({ beat, value, shape }: EnvelopePoint): string => [beat, value, shapeWord(shape)].join(":");

/** `1/cc/74` (送り方によっては `1/cc14/7` など) か、決まった入力だけなら `1/cc/74/<入力の ID>`。 */
export function sourceText({ input, channel, control }: MapSource): string {
  const { word, number } = sentBy(control);
  return [channel, word, number, ...(input === null ? [] : [input])].join("/");
}
