import { useKeyNames } from "../hooks/useKeys";
import { usePlayhead } from "../hooks/usePlayhead";
import type { Action } from "../logic/action";
import { tempoNow } from "../logic/songPace";
import { tempoChangesOf } from "../logic/songTempo";
import { stepTempo, tempoText } from "../logic/trackCommands";
import type { View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  run: (action: Action) => void;
}

/** 曲の頭のテンポ。途中で変わる曲では、どこのテンポかを言い、いま鳴るテンポが違えば、横に出す。 */
export function Tempo({ view, run }: Props) {
  const { tooltipOf } = useKeyNames();
  const { project } = view;
  const isChanging = tempoChangesOf(project).length > 0;
  return (
    <div className={`tempo${isChanging ? " changing" : ""}`}>
      <OpButton
        operation="tempo_down"
        aria-label="テンポを下げる"
        title={tooltipOf("tempo_down")}
        onClick={() => {
          run(stepTempo(-1));
        }}
      >
        −
      </OpButton>
      {isChanging && <span className="dim tempo-where">曲の頭</span>}
      <strong>{tempoText(project)}</strong>
      <span className="dim tempo-unit">BPM</span>
      <OpButton
        operation="tempo_up"
        aria-label="テンポを上げる"
        title={tooltipOf("tempo_up")}
        onClick={() => {
          run(stepTempo(1));
        }}
      >
        ＋
      </OpButton>
      {isChanging && <Now view={view} />}
    </div>
  );
}

/** 再生位置で鳴るテンポ。曲の頭と同じあいだは、出ない。テンポが変わったときにだけ、描き直す。 */
function Now({ view }: { view: View }) {
  const now = usePlayhead(view, ({ beats }) => tempoNow(view.project, beats));
  return now !== "" && <span className="dim tempo-now">いま {now}</span>;
}
