// シーンとクリップを、曲の終わりに置く。「終わり」はいつも曲全体のもの (どのトラックの配置よりもうしろの、小節の頭) なので、
// もう置いてあるものは切られない。DOM に依存しない。
import type { ClipSummary, Project, Scene } from "../types";
import type { Intent } from "./action";
import { clipIn, clipsOf } from "./clips";
import { refs, type ClipTarget } from "./rollDrag";
import { lacksSongs } from "./toldLists";
import { endOfSong } from "./songSight";

/** シーンの行のクリップを、曲の終わりに置く。場所は送る直前の曲から決めるので、続けて押せば、うしろに並ぶ。 */
export const sceneToSong =
  (scene: Pick<Scene, "id">): Intent =>
  (project) => {
    const start = endOfSong(project);
    if (start === null || rowOf(project, scene).length === 0) return null;
    return { type: "arrange_scene", scene: { id: scene.id }, start, length: null, rests: false };
  };

/** スロットのクリップを、曲の終わり (そのトラックのではなく、曲全体の) に置く。 */
export const clipToSong =
  (target: ClipTarget): Intent =>
  (project) => {
    const start = endOfSong(project);
    if (start === null || clipIn(project, target.clip)?.track.id !== target.track) return null;
    return { type: "arrange_add", ...refs(target), start, length: null };
  };

/** シーンの行にあるクリップ。 */
function rowOf({ scenes, tracks }: Project, { id }: Pick<Scene, "id">): ClipSummary[] {
  const row = scenes.findIndex((scene) => scene.id === id);
  return tracks.flatMap((track) => clipsOf(track)[row] ?? []);
}

const UNREAD = "曲を読んでいるので、まだ終わりが分かりません";

/** 曲の終わりに置けない理由。`scene` を渡せば、その行のことも見る。置けるなら null。 */
export function whyNotPut(project: Project, scene?: Pick<Scene, "id">): string | null {
  if (scene !== undefined && rowOf(project, scene).length === 0) return "このシーンには、クリップがありません";
  return lacksSongs(project) ? UNREAD : null;
}
