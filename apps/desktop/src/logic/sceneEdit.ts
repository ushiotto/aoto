// シーンの行での操作 (名前・並べ替え・複製・挿す・消す)。DOM に依存しない。
import { clipsInRow } from "./clips";
import type { Project, Scene, SceneId } from "../types";
import type { Confirmed, Ends, Intent, ScreenCommand } from "./action";

/**
 * シーンと一緒に消えるもの。確認が、何について尋ねているか (src/logic/trackEdit.ts の `askingNow`)。分からないトラックがあるあいだは、どの
 * クリップとも違う言葉: 分かったら、尋ね直す。
 */
export const rowOf = (project: Project, id: SceneId): string =>
  clipsInRow(project, id)
    ?.map((clip) => clip.id)
    .join(" ") ?? "unread";

/** 入力された名前に変える Command。前後の空白は落とす。空の名前と、いまと同じ名前は送らない (null)。 */
export function renameScene(scene: Scene, typed: string): ScreenCommand | null {
  const name = typed.trim();
  return name === "" || name === scene.name ? null : { type: "scene_rename", scene: { id: scene.id }, name };
}

/** 1 つ上 (`-1`)・下 (`1`) へ動かす。端なら、することがない。 */
export const nudgeScene =
  (id: SceneId, by: 1 | -1): Intent =>
  ({ scenes }) => {
    const at = scenes.findIndex((scene) => scene.id === id);
    if (at === -1 || scenes[at + by] === undefined) return null;
    return { type: "scene_move", scene: { id }, position: at + by + 1 };
  };

/** すぐ下に、空のシーンを挿す。名前は、下に足すときと同じ付け方。 */
export const insertBelow =
  (id: SceneId): Intent =>
  ({ scenes }) => {
    const at = scenes.findIndex((scene) => scene.id === id);
    return at === -1 ? null : { type: "scene_insert", position: at + 2, name: `Scene ${scenes.length + 1}` };
  };

/** すぐ下に、クリップごと複製する。 */
export const duplicateScene = (id: SceneId): ScreenCommand => ({ type: "scene_duplicate", scene: { id } });

/** 確かめたシーンを消す。一緒に消えるクリップが変わっていたら、消さずに `changed` を呼ぶ。 */
export const removeScene = (id: SceneId, changed: () => void, ends: Ends): Confirmed => ({
  confirmed: { type: "scene_remove", scene: { id } },
  changed,
  ...ends,
});

/** すぐ下のシーン。無ければ null。 */
export const sceneBelow = ({ scenes }: Project, id: SceneId): SceneId | null => {
  const at = scenes.findIndex((scene) => scene.id === id);
  return at === -1 ? null : (scenes[at + 1]?.id ?? null);
};
/** すぐ上のシーン。無ければ null。 */
export const sceneAbove = ({ scenes }: Project, id: SceneId): SceneId | null =>
  scenes[scenes.findIndex((scene) => scene.id === id) - 1]?.id ?? null;

/** 消す前の確認の言葉。一緒に消えるクリップが分からないあいだは、そう言う (「Yes」でも消えない: src/logic/premiseScenes.ts)。クリップの数も言う (行は狭いので、括弧に数だけ。くわしくは label と title)。`again` なら、クリップが変わったので尋ね直している。 */
export function removeSceneAsk(
  project: Project,
  { id, name }: Scene,
  again: boolean,
): { text: string; label: string; title: string } {
  const clips = clipsInRow(project, id);
  if (clips === null) {
    const label = `シーン ${name} を消しますか。一緒に消えるクリップを、まだ読んでいます`;
    return { text: "読んでいます…", label, title: "一緒に消えるクリップが分かるまで、消せません" };
  }
  const count = clips.length;
  const changed = again ? "クリップが変わりました。" : "";
  return {
    text: count === 0 && !again ? "Remove?" : `${again ? "Now" : "Remove"} (${count})?`,
    label: `${changed}シーン ${name}${count === 0 ? "" : ` と、クリップ ${count} つ`} を消しますか`,
    title: `このシーンを${count === 0 ? "" : `、クリップ ${count} つごと`}消す (Undo で戻せる)`,
  };
}
