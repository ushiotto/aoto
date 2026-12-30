import { useState } from "react";
import type { Project, Scene, SceneId } from "../types";
import { SCENE_ATTRIBUTE } from "./useSceneDrag";
import { useSteady } from "./useSteady";

export interface SceneFollowing {
  /** 欄を開いているシーン。消えていれば null。 */
  scene: Scene | null;
  toggle: (id: SceneId) => void;
  close: () => void;
}

/** シーンのフォローアクションの欄の開け閉め。閉じたら、フォーカスは、開いたボタンへ戻る。 */
export function useSceneFollow({ scenes }: Project): SceneFollowing {
  const [open, setOpen] = useState<SceneId | null>(null);
  const close = () => {
    document.querySelector<HTMLElement>(`[${SCENE_ATTRIBUTE}="${open ?? ""}"] .scene-follow`)?.focus();
    setOpen(null);
  };
  const toggle = useSteady((id: SceneId) => {
    if (id === open) close();
    else setOpen(id);
  });
  return { scene: scenes.find(({ id }) => id === open) ?? null, toggle, close };
}
