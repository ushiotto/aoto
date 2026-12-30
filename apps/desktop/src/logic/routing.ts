// 音の行き先 (リターン・グループ・センド) を、画面に見せて、つなぐ。DOM に依存しない。
// つなげるかどうかの決まりは、ここに書かない: 選べない行き先と理由は、アプリの表示 (`View.refused_routes` と `View.refused_adds`) から読むだけ。
import type { DeviceId, Project, RefusedTargets, Track, TrackId, TrackRole, View } from "../types";
import { MIX_PARAMETERS } from "../parameters";
import type { Intent, ScreenCommand } from "./action";
import { hasClips } from "./clips";
import { pointAt, type ChainHost } from "./host";
import type { HostId } from "./slots";
import { exact } from "./paramValue";
import { formatTrackNumber } from "./trackCommands";

const countOf = (project: Project, role: TrackRole) => project.tracks.filter((track) => track.role === role).length;

export const addReturn: Intent = (project) => ({
  type: "return_add",
  name: `Return ${countOf(project, "return") + 1}`,
});

export const addGroup: Intent = (project) => ({ type: "group_add", name: `Group ${countOf(project, "group") + 1}` });

/** 出力を `group` に入れる (null なら、マスターへ)。 */
export const setOutput = (track: TrackId, group: TrackId | null): ScreenCommand => ({
  type: "track_set_output",
  track: { id: track },
  group: group === null ? null : { id: group },
});

/** `to` へのセンドの量を決める。センドがなければ、作る。 */
export const setSend = (from: TrackId, to: TrackId, level_db: number): ScreenCommand => ({
  type: "send_set",
  track: { id: from },
  to: { id: to },
  level_db,
});

/**
 * 新しいセンド。量は、ストリップの音量の既定値 (範囲も同じ: Rust の `MixParam::VolumeDb`。答え合わせ: src/test/sendLevels.test.ts)。送る直前にもうあれば (Undo で
 * 戻っていた、ほかの誰かが足した)、何も送らない: 量も、取り出す場所も、そのまま残る。
 */
export const addSend =
  (from: TrackId, to: TrackId): Intent =>
  (project) => {
    const track = project.tracks.find(({ id }) => id === from);
    if (track === undefined || track.sends.some((send) => send.to === to)) return null;
    return setSend(from, to, MIX_PARAMETERS.volume_db.default);
  };

export const removeSend = (from: TrackId, to: TrackId): ScreenCommand => ({
  type: "send_remove",
  track: { id: from },
  to: { id: to },
});

/** ストリップの前から送るか・あとから送るかを、いまの逆にする。センドがもう無ければ、何も送らない。 */
export const togglePre =
  (from: TrackId, to: TrackId): Intent =>
  (project) => {
    const track = project.tracks.find(({ id }) => id === from);
    const send = track?.sends.find((one) => one.to === to);
    return send === undefined ? null : { type: "send_set_pre", track: { id: from }, to: { id: to }, pre: !send.pre };
  };

/** 画面に出すトラックの名前 (`09 Drums`)。番号は、並びの中の位置 (1 始まり。CLI の番号と同じ)。 */
export function labelsOf(tracks: readonly Track[]): ReadonlyMap<TrackId, string> {
  return new Map(tracks.map((track, at) => [track.id, `${formatTrackNumber(at + 1)} ${track.name}`]));
}

/** 選ぶ行き先 1 つ。 */
export interface Target {
  id: TrackId;
  label: string;
  /** 選べないなら、アプリが断る理由。 */
  refused: string | null;
}

/** 選択肢に出す文字。選べないなら、理由も。 */
export const targetText = ({ label, refused }: Target): string => (refused === null ? label : `${label} — ${refused}`);

/** 役割が `role` のもの (null なら、すべて)。 */
const targetsOf = (view: View, role: TrackRole | null, refused: readonly RefusedTargets[]): Target[] => {
  const labels = labelsOf(view.project.tracks);
  return view.project.tracks
    .filter((track) => role === null || track.role === role)
    .map(({ id, name }) => ({
      id,
      label: labels.get(id) ?? name,
      refused: refused.find(({ to }) => to.includes(id))?.reason ?? null,
    }));
};
/** 役割が `role` のものを、いまは足せない理由 (アプリが断る文)。足せるなら null。 */
export const addRefusal = (view: View, role: TrackRole): string | null =>
  view.refused_adds?.find((refused) => refused.role === role)?.reason ?? null;

const refusedFor = (view: View, track: Track) => view.refused_routes?.find((routes) => routes.track === track.id);

/** 出力の先に選べるグループ (選べないものも、理由と一緒に)。 */
export const outputTargets = (view: View, track: Track): Target[] =>
  targetsOf(view, "group", refusedFor(view, track)?.outputs ?? []);

/** これから送れるリターン (選べないものも、理由と一緒に)。もう送っているものは除く。 */
export const sendTargets = (view: View, track: Track): Target[] =>
  targetsOf(view, "return", refusedFor(view, track)?.sends ?? []).filter(
    ({ id }) => !track.sends.some(({ to }) => to === id),
  );

/** コンプレッサーの鍵を `source` にする (null なら、自分の入力)。 */
export const setKey = (host: HostId, device: DeviceId, source: TrackId | null): ScreenCommand => ({
  type: "device_set_key",
  track: pointAt(host),
  device: { id: device },
  source: source === null ? null : { id: source },
});

/** コンプレッサー `device` の鍵に選べるトラック・リターン・グループ (選べないものも、理由と一緒に)。いる場所は、先頭の「自分の入力」。マスターは、鍵にできない。 */
export const keyTargets = (view: View, host: ChainHost, device: DeviceId): Target[] =>
  targetsOf(view, null, view.refused_keys?.find((keys) => keys.device === device)?.sources ?? []).filter(
    ({ id }) => id !== host.id,
  );

/** `track` が入っているグループ。いちばん内側が先。 */
export function groupsAround(tracks: readonly Track[], track: Track): Track[] {
  const around: Track[] = [];
  let next = track.output;
  while (next !== null) {
    const id = next;
    const group = tracks.find((one) => one.id === id);
    // 輪は、アプリが作らせない。同じものに 2 度来たら、そこで止める (画面を固めない)。
    if (group === undefined || around.includes(group)) break;
    around.push(group);
    next = group.output;
  }
  return around;
}

/** 見出しの下に出す、音の行き先。 */
export interface Route {
  /** 入っているグループの段の数 (0 なら、直にマスターへ)。 */
  depth: number;
  /** すぐ外のもの (`09 Drums`、`Master`)。 */
  output: string;
  /** マスターまでの道のすべて (`09 Drums → 10 Mix → Master`)。 */
  path: string;
  sends: number;
}

const MASTER = "Master";

/** リターンかグループがあるか。なければ、音の行き先はマスターだけ。 */
export const isRouted = (tracks: readonly Track[]): boolean => tracks.some((track) => !hasClips(track));

/** `track` の行き先。リターンもグループもないプロジェクトでは、行き先は 1 つしかないので、null (何も出さない)。 */
export function routeOf(tracks: readonly Track[], track: Track): Route | null {
  if (!isRouted(tracks)) return null;
  const labels = labelsOf(tracks);
  const names = [...groupsAround(tracks, track).map(({ id, name }) => labels.get(id) ?? name), MASTER];
  return { depth: names.length - 1, output: names[0] ?? MASTER, path: names.join(" → "), sends: track.sends.length };
}

/** リターンやグループの列に並べる、そこへ来る音 1 つ。 */
export interface Feed {
  id: TrackId;
  text: string;
  /** グループの中の、何段めか (0 が、すぐ中のもの)。 */
  depth: number;
}

/** センドの量と、送り出す場所 (`-6 dB`、`-6 dB pre`)。 */
const sendText = ({ level_db, pre }: Track["sends"][number]) => `${exact(level_db)} dB${pre ? " pre" : ""}`;

/** グループの中身 (入れ子の中も) を、外から順に。グループの出力はグループにしか入らず、輪はない (Rust の `Project::check_routing`)。 */
export const insideOf = (tracks: readonly Track[], group: TrackId, depth = 0): { track: Track; depth: number }[] =>
  tracks
    .filter(({ output }) => output === group)
    .flatMap((track) => [{ track, depth }].concat(insideOf(tracks, track.id, depth + 1)));

/** トラックの集まりの名前。同じトラックの集まりなら (並びが違っても)、同じ文字列。 */
export const keyOf = (tracks: readonly Track[]): string =>
  tracks
    .map(({ id }) => id)
    .toSorted((a, b) => a - b)
    .join(" ");

/** `bus` へ来る音: グループなら中身 (入れ子の中も、外から順に)、リターンなら送り元と量。トラックには、来ない。 */
export function feedsOf(tracks: readonly Track[], bus: Track): Feed[] {
  const labels = labelsOf(tracks);
  const labelOf = ({ id, name }: Track) => labels.get(id) ?? name;
  if (bus.role === "group")
    return insideOf(tracks, bus.id).map(({ track, depth }) => ({ id: track.id, text: labelOf(track), depth }));
  return tracks.flatMap((track) => {
    const send = track.sends.find(({ to }) => to === bus.id);
    return send === undefined ? [] : [{ id: track.id, text: `${labelOf(track)} ${sendText(send)}`, depth: 0 }];
  });
}

/** トラックの列 1 つに出す、音の流れ。 */
export interface Flow {
  route: Route | null;
  feeds: Feed[];
  /** このトラックを消すと一緒に消える、グループの中身 (入れ子の中も)。グループでなければ空。 */
  inside: Track[];
}

export const flowOf = (tracks: readonly Track[], track: Track): Flow => ({
  route: routeOf(tracks, track),
  feeds: feedsOf(tracks, track),
  inside: insideOf(tracks, track.id).map(({ track: one }) => one),
});

/** `to` へのセンドの隣 (うしろ、なければ前) の宛先。消したあと、フォーカスを移す先。 */
export function neighbourSend(track: Track, to: TrackId): TrackId | null {
  const at = track.sends.findIndex((send) => send.to === to);
  return at === -1 ? null : ((track.sends[at + 1] ?? track.sends[at - 1])?.to ?? null);
}
