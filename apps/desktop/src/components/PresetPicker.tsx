import { useState } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Browsing } from "../hooks/usePresetAim";
import type { PresetActions } from "../hooks/usePresets";
import { usePresetSteps } from "../hooks/usePresetSteps";
import { newsPlace } from "../logic/presetNews";
import type { View } from "../types";
import { OpButton } from "./OpButton";
import { PresetList } from "./PresetList";
import { PresetTop } from "./PresetTop";

interface Props {
  view: View;
  browsing: Browsing;
  presets: PresetActions;
  close: () => void;
}

/**
 * プリセットの欄: 名前で探し、押して当て (1 回が Undo 1 回。続けて別のものを押せる)、いまの設定を保存し、自分のものの名前を変え・消す。
 * 当てられないものは、理由と一緒に、うしろに並ぶ。
 */
export function PresetPicker({ view, browsing, presets, close }: Props) {
  const { aim, place, title, refused } = browsing;
  const [typed, setTyped] = useState("");
  const steps = usePresetSteps(view, aim, presets);
  const target = useKeyTarget({ cancel: close });
  return (
    <section ref={steps.root} className="presets" aria-label="プリセット" {...target}>
      <div className="preset-bar">
        <strong className="fit" title={title}>
          {title}
        </strong>
        <OpButton operation="cancel" aria-label="プリセットの欄を閉じる" title="閉じる (Esc)" onClick={close}>
          ×
        </OpButton>
      </div>
      {refused !== null && <p className="dim">{refused}</p>}
      <PresetTop
        title={title}
        saves={aim.into === undefined}
        steps={steps}
        ready={presets.list !== null && refused === null}
        typed={typed}
        type={setTyped}
      />
      <PresetList
        presets={presets}
        at={newsPlace(view.document, aim)}
        typed={typed}
        place={{ ...place, refused }}
        steps={steps}
        load={(name) => {
          presets.load(view, name, aim);
        }}
      />
    </section>
  );
}
