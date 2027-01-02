import { useKeyNames } from "../hooks/useKeys";
import type { Pads } from "../hooks/usePads";
import type { Action } from "../logic/action";
import { layersOn, padName, strengthText } from "../logic/padGrid";
import { clearPads, knownPads, type Kit } from "../logic/pads";
import { noteName } from "../logic/rollMath";
import type { View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  track: Kit;
  pads: Pads;
  run: (action: Action) => void;
}

/** 選んだマスの名前と、聞く・消すボタン。強さで分けたパッドが重なっていれば、どれを直すかも選ぶ。 */
export function PadBar({ view, track, pads, run }: Props) {
  const { shortcutOf } = useKeyNames();
  const { choice, pad, pick } = pads;
  const key = noteName(choice.note);
  const layers = layersOn(track, choice.note);
  return (
    <>
      <div className="pad-actions">
        <strong className="pad-name fit">{pad === null ? key : `${key} ${padName(view.project, pad)}`}</strong>
        <OpButton
          operation="pad_play"
          disabled={pad === null}
          title="選んだパッドを、トラックを通して 1 度鳴らす (マス目の上では Enter)"
          onClick={pads.hear}
        >
          ▶ 聞く
        </OpButton>
        <OpButton
          operation="pad_remove"
          disabled={pad === null}
          title={`選んだパッドを消す (${shortcutOf("pad_remove")})`}
          onClick={pads.remove}
        >
          消す
        </OpButton>
        <OpButton
          operation="pads_clear"
          disabled={knownPads(track).length === 0}
          title="このトラックのパッドを、すべて消す (Undo で戻る)"
          onClick={() => {
            run(clearPads(track));
          }}
        >
          すべて消す
        </OpButton>
      </div>
      {layers.length > 1 && (
        <div className="pad-layers">
          {layers.map((layer) => (
            <OpButton
              key={layer.id}
              operation="pad_choose"
              className={layer.id === pad?.id ? "on" : undefined}
              aria-pressed={layer.id === pad?.id}
              title={padName(view.project, layer)}
              onClick={() => {
                pick(choice.note, layer.id);
              }}
            >
              {strengthText(layer) ?? "強さ 1–127"}
            </OpButton>
          ))}
        </div>
      )}
    </>
  );
}
