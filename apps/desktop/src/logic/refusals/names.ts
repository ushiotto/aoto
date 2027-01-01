// 断られた理由の文での、ものの呼び方。いま画面にあるものは名前で、番号で指されたものは番号で言う。ID で
// 指されたもので、画面に無いものは「そのトラック」: 理由が「無い」でなければ、アプリにはある (足す途中のものと、画面にまだ届いていないもの)。
import type {
  AssetId,
  ClipRef,
  DeviceId,
  EnvelopeTarget,
  Host,
  Location,
  MacroId,
  PadId,
  PlacementRef,
  Project,
  RackChainId,
  RackId,
  Ref,
  TrackId,
} from "../../types";
import { MIX_NAMES } from "../laneValues";
import { assetIn } from "../soundIndex";
import { finderIn, quoted, type Named } from "./find";
import { labelOf, spaced } from "./values";

type Target = EnvelopeTarget<DeviceId, TrackId, MacroId>;

const isGone = ({ ref, known }: Named): boolean => known === undefined && typeof ref !== "number";

/** 「その…」。ABC で始まる言葉の前は、空ける。 */
const that = (noun: string): string => spaced(`その${/^\w/u.test(noun) ? " " : ""}${noun}`);

/** 文の中での呼び方。すぐうしろに助詞が続く。 */
function callOf({ noun, ref, known }: Named): string {
  if (known !== undefined) return known;
  return typeof ref === "number" ? `${noun} ${ref} ` : that(noun);
}

/** それが無い、という文。 */
function lacking({ noun, ref, known }: Named, within = ""): string {
  if (typeof ref === "number") return `${within}${noun} ${ref} はありません`;
  return `${known ?? that(noun)}は、もうありません`;
}

export type Names = ReturnType<typeof namesIn>;

/** `project` にあるものの呼び方。 */
export function namesIn(project: Project) {
  const { trackNamed, deviceNamed, rackNamed, chainNamed, macroNamed, padNamed, placementNamed } = finderIn(project);
  const track = (ref: Host<Ref<TrackId>>): string => (ref === "master" ? "マスター" : callOf(trackNamed(ref)));
  /** ID だけの指し方。 */
  const trackId = (id: TrackId): string => track({ id });

  /** 先の、いちばん外側のもの (トラックの音量とパンには、ない)。 */
  const holderOf = (target: Target): Named | null => {
    if (target.type === "device_param") return deviceNamed(target.device);
    if (target.type === "macro") return macroNamed(target.macro);
    return target.type === "send_level" ? trackNamed({ id: target.to }) : null;
  };
  const target = (own: Target): string => {
    switch (own.type) {
      case "device_param":
        return `${callOf(deviceNamed(own.device))}の${labelOf(own.param)}`;
      case "track_mix":
        return quoted(MIX_NAMES[own.param]);
      case "send_level":
        return `${trackId(own.to)}へのセンド`;
      case "macro":
        return callOf(macroNamed(own.macro));
      default:
        return own satisfies never;
    }
  };

  /** 持ち主 `at` の中の、`noun` が無いこと。 */
  const missingIn = (
    at: Host<Ref<TrackId>>,
    noun: string,
    ref: Ref<number> | { clip: number },
    known?: string,
    inside = "に、",
  ): string => lacking({ noun, ref, known }, `${track(at)}${inside}`);

  return {
    track,
    trackId,
    device: (id: DeviceId) => callOf(deviceNamed(id)),
    rack: (id: RackId) => callOf(rackNamed(id)),
    chain: (id: RackChainId) => callOf(chainNamed(id)),
    macro: (id: MacroId) => callOf(macroNamed(id)),
    pad: (id: PadId) => callOf(padNamed(id)),
    placement: (ref: PlacementRef) => callOf(placementNamed(ref)),
    target,

    /** トラックが無いこと。 */
    noTrack: (ref: Ref<TrackId>) => lacking(trackNamed(ref)),
    /** 線の先が無い、という理由のとき: 先のデバイスかトラックが画面にも無ければ、そのことだけを言う。あれば null。 */
    goneTarget: (own: Target) => {
      const holder = holderOf(own);
      return holder !== null && isGone(holder) ? lacking(holder) : null;
    },
    /** 持ち主のない `noun` が無いこと。 */
    none: (noun: string, ref: Ref<number> | { clip: number }) => lacking({ noun, ref, known: undefined }),
    noScene: (ref: Ref<number>) => {
      const own = typeof ref === "number" ? undefined : project.scenes.find(({ id }) => id === ref.id);
      return lacking({ noun: "シーン", ref, known: own && own.name !== "" ? quoted(own.name) : undefined });
    },
    noAsset: (ref: Ref<AssetId>) => {
      const own = typeof ref === "number" ? undefined : assetIn(project.assets, ref.id);
      return lacking({ noun: "音", ref, known: own && quoted(own.source.name) });
    },
    missingIn,
    noDevice: (at: Host<Ref<TrackId>>, ref: Ref<DeviceId>) =>
      missingIn(at, "デバイス", ref, typeof ref === "number" ? undefined : deviceNamed(ref.id).known),
    noPad: (at: Ref<TrackId>, ref: Ref<PadId>) =>
      missingIn(at, "パッド", ref, typeof ref === "number" ? undefined : padNamed(ref.id).known),
    noRack: (at: Host<Ref<TrackId>>, ref: Ref<RackId>) =>
      missingIn(at, "ラック", ref, typeof ref === "number" ? undefined : rackNamed(ref.id).known),
    noChain: (at: Host<Ref<TrackId>>, ref: Ref<RackChainId>) =>
      missingIn(at, "チェーン", ref, typeof ref === "number" ? undefined : chainNamed(ref.id).known),
    noMacro: (at: Host<Ref<TrackId>>, id: MacroId) => missingIn(at, "マクロ", { id }, macroNamed(id).known),

    /** `at` のスロット。 */
    slot: (at: Ref<TrackId>, scene: ClipRef) =>
      `${track(at)}の${typeof scene === "number" ? `シーン ${scene} の` : "その"}スロット`,
    place: (at: Location) => placeText(at, track),
  };
}

/** 文書の中の場所。いつも番号で言う (トラックだけは名前)。 */
function placeText(at: Location, track: (ref: Host<number>) => string): string {
  switch (at.name) {
    case "project":
      return "プロジェクト";
    case "master":
      return "マスター";
    case "asset":
      return `音 ${at.of} `;
    case "mapping":
      return `MIDI の割り当て ${at.of} `;
    case "track":
      return track(at.of);
    case "device":
      return `${track(at.of.track)}のデバイス ${at.of.device} `;
    case "pad":
      return `${track(at.of.track)}のパッド ${at.of.pad} `;
    case "slot":
      return `${track(at.of.track)}のシーン ${at.of.scene} `;
    case "note":
      return `${track(at.of.track)}のシーン ${at.of.scene} のノート ${at.of.note} `;
    case "placement":
      return `${track(at.of.track)}の曲の配置 ${at.of.placement} `;
    case "placed_note":
      return `${track(at.of.track)}の曲の配置 ${at.of.placement} のノート ${at.of.note} `;
    default:
      return at satisfies never;
  }
}
