import { problemIn, type AssetActions } from "../hooks/useAssets";
import { sampleNote, type SampleRemedy } from "../logic/sampleState";
import type { Asset, SampleForm, View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  asset: Asset;
  /** 何にして鳴らすか。書かなければ、音のまま。 */
  form?: SampleForm;
  assets: AssetActions;
  /** 別の音を選ぶ欄を開く。無ければ (オーディオクリップの音は、選び直せない)、そのボタンを出さない。 */
  choose?: () => void;
}

const REMEDIES = {
  locate: { operation: "asset_locate", label: "探す…" },
  verify: { operation: "asset_verify", label: "確かめ直す" },
  list: { operation: "assets_open", label: "足りないファイル…" },
} as const;
/** 選び直すボタンは、選ぶものによって違う。 */
const CHOOSE = {
  sound: { operation: "sample_open", label: "別の音を選ぶ…" },
  table: { operation: "table_open", label: "別の表を選ぶ…" },
} as const;

/** 音の読み込みの状態の説明と、できることのボタン。鳴らせて、言うことが無ければ、何も出さない。 */
export function SoundState({ view, asset, form = "sound", assets, choose }: Props) {
  const note = sampleNote(view, asset.id, form);
  if (note === null) return null;
  const buttons: Readonly<Record<SampleRemedy, (() => void) | undefined>> = {
    locate: () => {
      assets.locate(view, asset, false);
    },
    verify: () => {
      assets.verify(view);
    },
    choose,
    list: () => {
      assets.show(true);
    },
  };
  const remedies = { ...REMEDIES, choose: CHOOSE[form] };
  return (
    <div className="sample-state">
      <output className={note.stuck ? "error" : undefined}>{note.text}</output>
      {note.remedies.map((remedy) =>
        buttons[remedy] === undefined ? null : (
          <OpButton key={remedy} operation={remedies[remedy].operation} onClick={buttons[remedy]}>
            {remedies[remedy].label}
          </OpButton>
        ),
      )}
    </div>
  );
}

/** 直前の音声ファイルの操作が、この文書で通らなかった理由。無ければ、何も出さない。 */
export function SoundProblem({ view, assets }: Pick<Props, "view" | "assets">) {
  const problem = problemIn(assets, view);
  return problem === null ? null : (
    <div className="sample-state error" role="alert">
      {problem}
    </div>
  );
}
