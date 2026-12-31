import type { ClipRef, CommandError, MacroRef, PlacementRef } from "../../types";
import type { Names } from "./names";

/** 指したものが無い、という理由。 */
export type MissingReason = Extract<CommandError, { name: `no_such_${string}` }>;

/** クリップの指し方。シーンの ID で指したものは、ID だけを持つ。 */
const clipRef = (ref: ClipRef | PlacementRef) => (typeof ref === "object" && "id" in ref ? { id: ref.id } : ref);

const noMacro = (at: Parameters<Names["noMacro"]>[0], macro: MacroRef, names: Names): string =>
  "id" in macro ? names.noMacro(at, macro.id) : names.missingIn(at, "マクロ", macro.macro);

/** 指したものが無いこと。もう無いものなら、そのことだけを言う。 */
export function missingText(why: MissingReason, names: Names): string {
  switch (why.name) {
    case "no_such_track":
      return names.noTrack(why.of);
    case "no_such_scene":
      return names.noScene(why.of);
    case "no_such_clip":
      return names.missingIn(why.of.track, "クリップ", clipRef(why.of.clip));
    case "no_such_placement":
      return names.missingIn(why.of.track, "配置", clipRef(why.of.placement), undefined, "の曲に、");
    case "no_such_note":
      return names.none("ノート", why.of);
    case "no_such_device":
      return names.noDevice(why.of.track, why.of.device);
    case "no_such_pad":
      return names.noPad(why.of.track, why.of.pad);
    case "no_such_asset":
      return names.noAsset(why.of);
    case "no_such_mapping":
      return names.none("MIDI の割り当て", why.of);
    case "no_such_lfo":
      return names.missingIn(why.of.track, "LFO", why.of.lfo);
    case "no_such_rack":
      return names.noRack(why.of.track, why.of.rack);
    case "no_such_rack_chain":
      return names.noChain(why.of.track, why.of.chain);
    case "no_such_macro":
      return noMacro(why.of.track, why.of.macro, names);
    case "no_such_track_place":
      return `トラックは、そこへは動かせません。置けるのは ${why.of.last} 番目までです (グループは、中身ごと動きます)`;
    case "no_such_scene_place":
      return `シーンは、そこへは動かせません。置けるのは ${why.of.last} 番目までです`;
    default:
      return why satisfies never;
  }
}
