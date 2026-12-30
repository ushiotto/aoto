import type { Action } from "../logic/action";
import { mapScene } from "../logic/mapTargets";
import { ROW_WORDS, sceneFollowWords, type RowPhase } from "../logic/sceneFollow";
import { sceneToSong, whyNotPut } from "../logic/songPut";
import { launchScene } from "../logic/trackCommands";
import type { Project, Scene } from "../types";
import { OpButton } from "./OpButton";
import { WhyButton } from "./WhyButton";

interface Props {
  project: Project;
  scene: Scene;
  run: (action: Action) => void;
  /** 消してよいか、尋ねる。 */
  ask: () => void;
  phase: RowPhase | null;
  followed: boolean;
  /** フォローアクションの欄を開け閉めする。 */
  follow: () => void;
}

/** シーンの行のボタン: 鳴らす (名前)、行のフォローアクション、曲の終わりに置く、消す。 */
export function SceneButtons({ project, scene, run, ask, phase, followed, follow }: Props) {
  const words = sceneFollowWords(project, scene);
  return (
    <>
      <OpButton
        operation="scene_launch"
        {...mapScene(scene.id)}
        className={`scene${phase === null ? "" : ` row-${phase}`}`}
        title={[scene.name, phase === null ? "" : ROW_WORDS[phase]].filter(Boolean).join(" — ")}
        onClick={() => {
          run(launchScene(scene));
        }}
      >
        <span className="fit">{scene.name}</span>
      </OpButton>
      <OpButton
        operation="scene_follow_open"
        className={`scene-follow${words === "" ? "" : " on"}`}
        aria-label={`${scene.name} のフォローアクション`}
        aria-expanded={followed}
        title={words || "起動した行が、決めた長さだけ鳴ったあとにすること"}
        onClick={follow}
      >
        »
      </OpButton>
      <WhyButton
        operation="scene_to_song"
        className="scene-put"
        aria-label={`曲の終わりに ${scene.name} を置く`}
        title={`${scene.name} のクリップを、曲の終わりに置く (鳴らさない)`}
        why={whyNotPut(project, scene)}
        onClick={() => {
          run(sceneToSong(scene));
        }}
      >
        +曲
      </WhyButton>
      <OpButton
        operation="scene_remove"
        className="scene-remove"
        aria-label={`シーン ${scene.name} を消す`}
        title="シーンを、クリップごと消す"
        onClick={ask}
      >
        ×
      </OpButton>
    </>
  );
}
