// いちばん新しい編集が、頼まれたことのほかに起こしたこと (Rust の `Aftermath`) の、画面の言葉。下の帯に 1 行で出す: 何かがいなくなった場所は、
// もう画面にないかもしれない。どれも「何がいくつどうなった: だれの何」の形で、次の編集 (Undo を含む) で、答えごと消える。
import type { Aftermath, ChainHearing, DroppedMapping, PadCount, Project, RemovedTime, TrackId } from "../types";
import { masterOf } from "./host";
import type { LaneTarget } from "./laneScale";
import { captionOf, macroText, paramText } from "./macros";
import { sourceText } from "./mapWords";
import { MIX_NAMES } from "./laneValues";
import { beatsText } from "./songFade";
import { formatSignature } from "./transport";

/** 1 種類に並べる名前の数。残りは、いくつあるかだけを言う。 */
const SHOWN = 3;

interface Told {
  /** 何がいくつ、どうなったか。帯に入りきらないと後ろから欠けるので、名前より前に置く。 */
  what: string;
  names: readonly string[];
}

/** `items` の名前。続けて同じもの (`who`) が持っていれば、1 度だけ言う。 */
function named<T>(items: readonly T[], what: (item: T) => string, who?: (item: T) => string): string[] {
  const shown = items.slice(0, SHOWN);
  const owners = who ? [...new Set(shown.map((item) => who(item)))] : [""];
  const lists = owners.map((owner) => {
    const own = shown.filter((item) => (who?.(item) ?? "") === owner).map((item) => what(item));
    return `${owner === "" ? "" : `${owner}: `}${own.join("、")}`;
  });
  return items.length > SHOWN ? [...lists, `ほか ${items.length - SHOWN}`] : lists;
}

/** 種類 1 つぶん。何もなければ、何も言わない。 */
const tell = <T>(items: readonly T[], what: string, ...names: [(item: T) => string, ((item: T) => string)?]): Told[] =>
  items.length === 0 ? [] : [{ what, names: named(items, ...names) }];

const trackName = ({ tracks }: Project, id: TrackId): string => tracks.find((track) => track.id === id)?.name ?? "";

/** エンベロープの先の、画面での名前 (トラックは言わない)。 */
export function lineText(project: Project, target: LaneTarget): string {
  switch (target.type) {
    case "device_param":
      return paramText(target.param);
    case "track_mix":
      return MIX_NAMES[target.param];
    case "send_level":
      return `→ ${trackName(project, target.to)}`;
    case "macro":
      return macroText(project, target.macro);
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
      return `${on} · ${MIX_NAMES[target.param]}`;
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
    case "track_off":
      return `${on} · オフ`;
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

const padCount = (counts: readonly PadCount[]): number => counts.reduce((sum, { pads }) => sum + pads, 0);

const racksOf = (project: Project) => [...project.tracks, masterOf(project)].flatMap(({ racks = [] }) => racks);

type Seen = Aftermath & { project: Project };
type Kind = keyof Aftermath;
type KeptKind = "short_bars" | "stayed_targets" | "returned_pads" | "chain_hearing";

/** なくしたもの (Undo で戻る)。種類を足したら、ここか {@link KEPT} に書くまで型が通らない。 */
const LOST: Readonly<Record<Exclude<Kind, KeptKind>, (seen: Seen) => readonly Told[]>> = {
  dropped_envelopes: ({ project, dropped_envelopes: lost = [] }) =>
    tell(
      lost,
      `先のない線 ${lost.length} 本が外れた`,
      ({ target }) => lineText(project, target),
      ({ track }) => `${trackName(project, track)} のクリップ`,
    ),
  dropped_macro_targets: ({ project, dropped_macro_targets: lost = [] }) => {
    const all = racksOf(project).flatMap(({ macros = [] }) =>
      macros.map((one, index) => [one.id, captionOf(one, index)] as const),
    );
    const captions = new Map(all);
    return tell(
      lost,
      `マクロの先 ${lost.length} 個が外れた`,
      ({ param }) => paramText(param),
      ({ macro }) => captions.get(macro) ?? "マクロ",
    );
  },
  dropped_mappings: ({ project, dropped_mappings: lost = [] }) =>
    tell(
      lost,
      `MIDI の割り当て ${lost.length} 個が消えた`,
      (own) => `${sourceText(own.source)} (${goneText(project, own)})`,
    ),
  dropped_pads: ({ project, dropped_pads: lost = [] }) =>
    tell(lost, `隠れていたドラムのパッド ${padCount(lost)} 枚が消えた`, ({ track }) => trackName(project, track)),
  removed_time: ({ removed_time: lost = [] }) => {
    const sum = (key: keyof RemovedTime) => lost.reduce((all, own) => all + own[key], 0);
    const parts = [
      [sum("placements"), "配置"],
      [sum("points"), "線の点"],
      [sum("tempos"), "テンポの変化"],
      [sum("signatures"), "拍子の変化"],
    ] as const;
    const gone = parts.filter(([count]) => count > 0).map(([count, what]) => `${what} ${count} 個`);
    return gone.length === 0 ? [] : [{ what: `曲から${gone.join("と")}が消えた`, names: [] }];
  },
  unchained_pads: ({ project, unchained_pads: lost = [] }) =>
    tell(lost, `出ていたチェーンがなくなり、パッド ${padCount(lost)} 枚が名指しなしに戻った`, ({ track }) =>
      trackName(project, track),
    ),
};

/** もとに残したものと、戻ったもの (なくしてはいない)。 */
const KEPT: Readonly<Record<KeptKind, (seen: Seen) => readonly Told[]>> = {
  short_bars: ({ short_bars: short = [] }) =>
    tell(
      short,
      `途中で終わる小節が ${short.length} つできた`,
      ({ bar, beats, signature }) => `小節 ${bar} (${formatSignature(signature)}) は ${beatsText(beats)} 拍まで`,
    ),
  stayed_targets: ({ project, stayed_targets: stayed = [] }) => {
    const chains = racksOf(project).flatMap((rack) => rack.chains);
    const names = new Map(chains.map(({ id, name }) => [id, name] as const));
    const total = stayed.reduce((sum, own) => sum + own.envelopes + own.lfo_targets + own.mappings, 0);
    return tell(
      stayed,
      `もとのチェーンに ${total} 個を残した`,
      ({ envelopes, lfo_targets, mappings }) =>
        (
          [
            ["エンベロープ", envelopes],
            ["LFO", lfo_targets],
            ["MIDI の割り当て", mappings],
          ] as const
        )
          .filter(([, count]) => count > 0)
          .map(([kind, count]) => `${kind} ${count}`)
          .join("、"),
      ({ chain }) => {
        const name = names.get(chain) ?? "";
        return name === "" ? "チェーンの写し" : `${name} の写し`;
      },
    );
  },
  returned_pads: ({ project, returned_pads: back = [] }) =>
    tell(back, `前に作ったパッドも戻り、いま ${padCount(back)} 枚`, ({ track }) => trackName(project, track)),
  chain_hearing: ({ project, chain_hearing: heard = [] }) => {
    const chains = racksOf(project).flatMap((rack) =>
      rack.chains.map(({ id, name }, index) => [id, name === "" ? `チェーン ${index + 1}` : name] as const),
    );
    const names = new Map(chains);
    const said = ({ chain }: ChainHearing) => names.get(chain) ?? "チェーン";
    return [
      ...tell(
        heard.filter(({ pads }) => pads > 0),
        "名指ししたパッドだけが入るようになったチェーンがある",
        said,
      ),
      ...tell(
        heard.filter(({ pads }) => pads === 0),
        "名指しのないパッドがすべて入るようになったチェーンがある",
        said,
      ),
    ];
  },
};

const said = (told: readonly Told[]) => told.map(({ what }) => what).join("、");

/** 下の帯に出す 1 行: 起きたことと数がすべて先、名前はあと。何も起きていなければ null。 */
export function aftermathText(seen: Seen): string | null {
  const lost = Object.values(LOST).flatMap((of) => of(seen));
  const kept = Object.values(KEPT).flatMap((of) => of(seen));
  const all = [...lost, ...kept];
  if (all.length === 0) return null;
  const heads = [lost.length > 0 ? `${said(lost)} (Undo で戻る)` : "", said(kept)].filter((head) => head !== "");
  // 数だけで足りるもの (抜いた時間) には、名前がない。
  const names = all.flatMap((told) => told.names);
  return [heads.join("、"), ...(names.length > 0 ? [names.join("、")] : [])].join(": ");
}
