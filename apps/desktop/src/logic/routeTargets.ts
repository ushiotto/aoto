// 音の行き先の選択肢: 選べないものも、アプリが断る理由を画面の文にして、一緒に出す。DOM に依存しない。
// つなげるかどうかの決まりは、ここに書かない: アプリの表示 (`View.refused_routes`・`refused_adds`・`refused_keys`) から読むだけ。
import type { CommandError, DeviceId, RefusedTargets, Track, TrackId, TrackRole, View } from "../types";
import type { ChainHost } from "./host";
import { reasonText } from "./refusals/command";
import { labelsOf } from "./routing";

/** 選ぶ行き先 1 つ。 */
export interface Target {
  id: TrackId;
  label: string;
  /** 選べないなら、アプリが断る理由。 */
  refused: string | null;
}

/** 選択肢に出す文字。選べないなら、理由も。 */
export const targetText = ({ label, refused }: Target): string => (refused === null ? label : `${label} — ${refused}`);

/** アプリが断る理由の、画面の文。断らないなら null。 */
const reasonIn = (refused: { why: CommandError } | undefined, { project }: View): string | null =>
  refused === undefined ? null : reasonText(refused.why, project);

/** 役割が `role` のもの (null なら、すべて)。 */
const targetsOf = (view: View, role: TrackRole | null, refused: readonly RefusedTargets[]): Target[] => {
  const labels = labelsOf(view.project.tracks);
  return view.project.tracks
    .filter((track) => role === null || track.role === role)
    .map(({ id, name }) => ({
      id,
      label: labels.get(id) ?? name,
      refused: reasonIn(
        refused.find(({ to }) => to.includes(id)),
        view,
      ),
    }));
};
/** 役割が `role` のものを、いまは足せない理由 (アプリが断るわけを、画面の文で)。足せるなら null。 */
export const addRefusal = (view: View, role: TrackRole): string | null =>
  reasonIn(
    view.refused_adds?.find((refused) => refused.role === role),
    view,
  );

const refusedFor = (view: View, track: Track) => view.refused_routes?.find((routes) => routes.track === track.id);

/** 出力の先に選べるグループ (選べないものも、理由と一緒に)。 */
export const outputTargets = (view: View, track: Track): Target[] =>
  targetsOf(view, "group", refusedFor(view, track)?.outputs ?? []);

/** これから送れるリターン (選べないものも、理由と一緒に)。もう送っているものは除く。 */
export const sendTargets = (view: View, track: Track): Target[] =>
  targetsOf(view, "return", refusedFor(view, track)?.sends ?? []).filter(
    ({ id }) => !track.sends.some(({ to }) => to === id),
  );

/** コンプレッサー `device` の鍵に選べるトラック・リターン・グループ (選べないものも、理由と一緒に)。いる場所は、先頭の「自分の入力」。マスターは、鍵にできない。 */
export const keyTargets = (view: View, host: ChainHost, device: DeviceId): Target[] =>
  targetsOf(view, null, view.refused_keys?.find((keys) => keys.device === device)?.sources ?? []).filter(
    ({ id }) => id !== host.id,
  );
