// いちばん新しい編集が、頼まれたことのほかに起こしたこと (Rust の `Aftermath`) の、画面の言葉。下の帯に 1 行で出す: 何かがいなくなった場所は、
// もう画面にないかもしれない。どれも「だれ: 何が どうなった」の形で、次の編集 (Undo を含む) で、答えごと消える。
import type { Aftermath, DroppedMapping, MixParam, Project, TrackId } from "../types";
import { masterOf } from "./host";
import type { LaneTarget } from "./laneScale";
import { captionOf, paramText } from "./macros";
import { sourceText } from "./mapWords";

/** 1 行に並べる数。残りは、いくつあるかだけを言う。 */
const SHOWN = 3;

interface Told {
  who: string;
  what: readonly string[];
  /** 何がどうなったか (「が外れた」)。 */
  end: string;
}

const listed = (what: readonly string[]): string =>
  [...what.slice(0, SHOWN), ...(what.length > SHOWN ? [`ほか ${what.length - SHOWN}`] : [])].join("、");

/** `items` を、だれのものかでまとめる (はじめに出た順)。 */
function byWho<T>(items: readonly T[], who: (item: T) => string, what: (item: T) => string, end: string): Told[] {
  const names = [...new Set(items.map((item) => who(item)))];
  return names.map((name) => ({
    who: name,
    what: items.filter((item) => who(item) === name).map((item) => what(item)),
    end,
  }));
}

const MIX: Readonly<Record<MixParam, string>> = { volume_db: "音量", pan: "パン" };

const trackName = ({ tracks }: Project, id: TrackId): string => tracks.find((track) => track.id === id)?.name ?? "";

function lineText(project: Project, target: LaneTarget): string {
  switch (target.type) {
    case "device_param":
      return paramText(target.param);
    case "track_mix":
      return MIX[target.param];
    case "send_level":
      return `→ ${trackName(project, target.to)}`;
    default:
      return target satisfies never;
  }
}

/** 消えた先の名前。トラックとマクロとリターンの名前は、もう画面では引けないので、答えが持ってくる。 */
function goneText(project: Project, { target, track, name }: DroppedMapping): string {
  const on = track ?? masterOf(project).name;
  switch (target.type) {
    case "device_param":
      return `${on} · ${paramText(target.param)}`;
    case "track_mix":
      return `${on} · ${MIX[target.param]}`;
    case "send_level":
      return `${on} → ${name ?? ""}`;
    case "macro":
      return `${on} · ${name ?? ""}`;
    case "clip_launch":
      return `${on} · クリップ`;
    case "track_stop":
      return `${on} · クリップを止める`;
    case "track_arm":
      return `${on} · R`;
    case "track_mute":
      return `${on} · ミュート`;
    case "track_solo":
      return `${on} · ソロ`;
    case "scene_launch":
      return "シーン";
    case "master_volume":
      return `${on} · 音量`;
    case "play_stop":
    case "transport_start":
    case "transport_stop":
      return "再生";
    default:
      return target satisfies never;
  }
}

type Seen = Aftermath & { project: Project };
type Kind = keyof Aftermath;

/** なくしたもの (Undo で戻る)。種類を足したら、ここか {@link KEPT} に書くまで型が通らない。 */
const LOST: Readonly<Record<Exclude<Kind, "stayed_targets">, (seen: Seen) => readonly Told[]>> = {
  dropped_envelopes: ({ project, dropped_envelopes: lost = [] }) =>
    byWho(
      lost,
      ({ track }) => `${trackName(project, track)} のクリップ`,
      ({ target }) => lineText(project, target),
      "の線は、置いた先にないので外れた",
    ),
  dropped_macro_targets: ({ project, dropped_macro_targets: lost = [] }) => {
    const racks = [...project.tracks, masterOf(project)].flatMap(({ racks: own = [] }) => own);
    const named = racks.flatMap(({ macros = [] }) =>
      macros.map((one, index) => [one.id, captionOf(one, index)] as const),
    );
    const names = new Map(named);
    return byWho(
      lost,
      ({ macro }) => names.get(macro) ?? "マクロ",
      ({ param }) => paramText(param),
      "が外れた",
    );
  },
  dropped_mappings: ({ project, dropped_mappings: lost = [] }) =>
    byWho(
      lost,
      () => "MIDI の割り当て",
      (own) => `${sourceText(own.source)} (${goneText(project, own)})`,
      "が消えた",
    ),
};

/** もとに残したもの (なくしてはいない)。 */
const KEPT: Readonly<Record<Extract<Kind, "stayed_targets">, (seen: Seen) => readonly Told[]>> = {
  stayed_targets: ({ project, stayed_targets: stayed = [] }) => {
    const racks = [...project.tracks, masterOf(project)].flatMap(({ racks: own = [] }) => own);
    const chains = new Map(racks.flatMap((rack) => rack.chains).map(({ id, name }) => [id, name] as const));
    return stayed.map(({ chain, envelopes, lfo_targets, mappings }) => {
      const counts = [
        ["エンベロープ", envelopes],
        ["LFO", lfo_targets],
        ["MIDI の割り当て", mappings],
      ] as const;
      const name = chains.get(chain) ?? "";
      return {
        who: name === "" ? "チェーンの写し" : `${name} の写し`,
        what: counts.filter(([, count]) => count > 0).map(([kind, count]) => `${kind} ${count}`),
        end: "は、もとのチェーンに残した",
      };
    });
  },
};

const said = (all: readonly Told[]) => all.map(({ who, what, end }) => `${who}: ${listed(what)} ${end}`);

/** 下の帯に出す 1 行。何も起きていなければ null。 */
export function aftermathText(seen: Seen): string | null {
  const lost = said(Object.values(LOST).flatMap((tell) => tell(seen)));
  const kept = said(Object.values(KEPT).flatMap((tell) => tell(seen)));
  const all = [...lost, ...(lost.length > 0 ? ["⌘Z で戻る"] : []), ...kept];
  return all.length === 0 ? null : all.join("。");
}
