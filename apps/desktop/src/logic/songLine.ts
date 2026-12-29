// 曲の画面の下の欄に開く、曲の時間の線: どのトラックの、どの値か。画面だけの状態で、プロジェクトにも Undo にも CLI にも入らない。
// DOM に依存しない。
import type { PlacementSummary, Project, View } from "../types";
import { groupsOf, laneKey, valueAt, type LaneGroup, type LaneValue } from "./laneValues";
import type { LinePlace } from "./lineContent";
import { findLineHost, lineHostsOf, type LineHost } from "./lineHost";
import type { Chosen, HostId } from "./slots";
import type { SongRowShown } from "./songRows";
import { songTracks } from "./songSight";
import type { Sight } from "./window";

export interface LineShown {
  /** 欄を開いているか。閉じているあいだも、トラックと値は覚えておく。 */
  open: boolean;
  /** 選んだ配置についていくか、欄で選んだトラックかマスター。まだ何も選んでいなければ null。 */
  track: HostId | null;
  /** トラックごとの、最後に見ていた値の名前 (`laneKey`)。 */
  values: ReadonlyMap<HostId, string>;
}
export const LINE_CLOSED: LineShown = { open: false, track: null, values: new Map() };

/** 開ける・閉じる、トラックを替える、そのトラックで見る値を替える。 */
export type LineChange = { open: boolean } | { track: HostId } | { track: HostId; value: string };

export function lineChanged(line: LineShown, change: LineChange): LineShown {
  if ("open" in change) return line.open === change.open ? line : { ...line, open: change.open };
  if ("value" in change)
    return { ...line, track: change.track, values: new Map(line.values).set(change.track, change.value) };
  return line.track === change.track ? line : { ...line, track: change.track };
}

/** 欄に見せるもの。 */
export interface LineView {
  track: LineHost;
  groups: readonly LaneGroup[];
  value: LaneValue;
}

/**
 * 欄に見せるトラックと値。覚えているトラックが無ければ (消えた)、選んでいる配置のもの、それも無ければ、はじめのもの (トラックが 1 つも無ければ、マスター)。覚えている値がそこに
 * 無ければ (デバイスを消した)、はじめの値 (音量)。どちらも、戻ってくれば、また見せる。
 */
export function lineView(project: Project, line: LineShown, selected: Chosen | null): LineView | null {
  const own = (id: HostId | null | undefined) => findLineHost(project, id);
  const track = own(line.track) ?? own(selected?.track) ?? lineHostsOf(project)[0];
  if (track === undefined) return null;
  const drawn = new Set(track.lines?.map(({ target }) => laneKey(target)));
  const groups = groupsOf(project, track, (key) => drawn.has(key));
  const kept = valueAt(track, groups, line.values.get(track.id) ?? null);
  const value = kept ?? valueAt(track, groups, groups[0]?.options[0]?.key ?? null);
  return value && { track, groups, value };
}

/** 点を読んでおく線。曲の画面で、欄を開いているあいだだけ。 */
export function lineWanted(
  view: View | null,
  { song, line, selected }: { song: boolean; line: LineShown; selected: Chosen | null },
): LinePlace | null {
  const seen = view && song && line.open ? lineView(view.project, line, selected) : null;
  return seen && { track: seen.track.id, target: seen.value.target };
}

/** 線のうしろに薄く見せる、配置のあるところ。掴んでいる配置は、もとのところではなく、行き先に出す。 */
export function bandsOf(row: SongRowShown | undefined): readonly Sight[] {
  if (row === undefined) return [];
  const lifted = new Set(row.lifted.map(({ clip }) => clip.id));
  const still = (row.track.song?.placements ?? []).filter(({ clip }) => !lifted.has(clip.id));
  // 行き先と重なってもよい: 帯は、どれも同じ色。
  return [...still, ...(row.moving?.places ?? [])].toSorted((a, b) => a.start - b.start);
}

/** 線の欄のトラックの {@link bandsOf}。`shown` は、曲の画面に描いている行。 */
export function lineBands(
  project: Project,
  line: LineShown,
  selected: Chosen | null,
  shown: (range: { from: number; to: number }) => readonly SongRowShown[],
): readonly Sight[] {
  const track = line.open ? lineView(project, line, selected)?.track.id : undefined;
  const from = songTracks(project).findIndex((row) => row.track.id === track);
  return from === -1 ? [] : bandsOf(shown({ from, to: from + 1 })[0]);
}

/** 配置の中に、その先を動かす線があるか。鳴る範囲に点のない線は、何も動かさない。 */
const hasLine = ({ clip: { lines = [], silent = [] } }: PlacementSummary, key: string) =>
  lines.some((own) => laneKey(own) === key) && !silent.some((own) => laneKey(own) === key);

/**
 * 開いている線が、拍 `beat` で値を動かしていないなら、そのわけ。線が無いか、動かしていれば null。手での上書きは、「線に戻す」ボタンが言う。
 * 止まっているあいだは、クリップは鳴らないので、線が動かしている。
 */
export function whyResting({ playhead }: Pick<View, "playhead">, { track, value }: LineView, beat: number) {
  if (track.lines?.some(({ target }) => laneKey(target) === value.key) !== true) return null;
  if (playhead.sources?.some((own) => own.track === track.id && own.source !== "song") === true)
    return "曲から離れています。いまは、この線では動きません";
  if (!playhead.rolling) return null;
  const here = track.song?.placements?.find(({ start, end }) => start <= beat && beat < end);
  return here !== undefined && hasLine(here, value.key) ? `ここは、配置「${here.clip.name}」の中の線が先です` : null;
}

export const NO_LINES = "曲の時間の線。配置を動かしても、線は動きません";
