import type { Action } from "../logic/action";
import { isWriting } from "../logic/touch";
import { armWriting, writingTitle } from "../logic/writing";
import type { View } from "../types";
import { OpButton } from "./OpButton";
import { ResumeButton } from "./ResumeButton";

interface Props {
  view: Pick<View, "project" | "playhead" | "song_recording">;
  run: (action: Action) => void;
}

/** 手の動きとエンベロープのあいだのボタン: 動きを書く、上書きを戻す。 */
export function HandControls({ view, run }: Props) {
  return (
    <>
      <WriteButton view={view} run={run} />
      <ResumeButton view={view} run={run} />
    </>
  );
}

/** つまみの動きを、鳴っているクリップのエンベロープに書くかどうか。録音とは別。 */
function WriteButton({ view, run }: Props) {
  const armed = isWriting(view);
  return (
    <OpButton
      operation="envelope_arm"
      className={armed ? "writing" : undefined}
      aria-label="つまみの動きを書く"
      aria-pressed={armed}
      title={writingTitle(view)}
      onClick={() => {
        run(armWriting(!armed));
      }}
    >
      Write
    </OpButton>
  );
}
