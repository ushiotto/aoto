import type { PresetSteps } from "../hooks/usePresetSteps";
import { OpButton } from "./OpButton";
import { PresetAsk } from "./PresetAsk";
import { EditInput, SearchInput } from "./TextFields";

interface Props {
  /** 保存するものの名前。 */
  title: string;
  /** 保存もできる欄か (足すだけの欄なら、保存するものがない)。 */
  saves: boolean;
  /** 保存すると一緒に入る、ドラムのパッドのこと。なければ null。 */
  pads: string | null;
  steps: PresetSteps;
  /** 一覧を読めているか。同じ名前があるかが分からないうちは、保存を始めない。 */
  ready: boolean;
  typed: string;
  type: (typed: string) => void;
}

/** 一覧の上: ふだんは、探す欄と保存のボタン。保存する名前を打つあいだは名前の欄、置き換え・削除の前は確認。 */
export function PresetTop({ title, saves, pads, steps, ready, typed, type }: Props) {
  const { step } = steps;
  if (step?.do === "replace" || step?.do === "delete") return <PresetAsk step={step} answer={steps.answer} />;
  if (step?.do === "name")
    return (
      <>
        <div className="preset-bar">
          <EditInput
            className="preset-name"
            label="保存するプリセットの名前"
            text=""
            proposed
            onCommit={steps.commit}
            onCancel={steps.cancel}
            onLeave={steps.leave}
          />
          <span className="dim">Enter で保存</span>
        </div>
        {pads !== null && <p className="dim">{pads}</p>}
      </>
    );
  return (
    <div className="preset-bar">
      <SearchInput focused label="プリセットを名前で探す" value={typed} onChange={type} />
      {saves && (
        <OpButton
          operation="preset_save"
          title={`${title} の、いまの設定をプリセットとして保存する`}
          disabled={!ready}
          onClick={steps.name}
        >
          保存…
        </OpButton>
      )}
    </div>
  );
}
