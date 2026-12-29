import type { AssetActions } from "../hooks/useAssets";
import type { OperationId } from "../logic/keymap";
import type { Asset, View } from "../types";
import { OpButton } from "./OpButton";
import { SoundPicker } from "./SoundPicker";

/** 音を選ぶことと、外すこと。 */
export interface Picking {
  /** ボタンの操作の名前。 */
  operations: { choose: OperationId; clear: OperationId };
  choose: (asset: Asset) => void;
  clear: () => void;
}

interface Props {
  id: string;
  view: View;
  /** いま選んでいる音。 */
  chosen: Asset | null;
  assets: AssetActions;
  picking: Picking;
  close: () => void;
}

/**
 * サンプラーかパッドの音を選ぶ欄: プロジェクトの音声ファイルの一覧と検索、取り込み、外す。選んでも閉じない (続けて聞き比べる)。
 * 取り込んだだけでは、選ばない: 1 回の操作は、依頼 1 つ。取り込んだものは、一覧の先頭に出る。
 */
export function SamplePicker({ id, view, chosen, assets, picking, close }: Props) {
  return (
    <SoundPicker
      id={id}
      view={view}
      chosen={chosen}
      assets={assets}
      operation={picking.operations.choose}
      choose={picking.choose}
      close={close}
    >
      <OpButton
        operation={picking.operations.clear}
        disabled={chosen === null}
        title="音を外す (音声ファイルは、プロジェクトに残る)"
        onClick={picking.clear}
      >
        外す
      </OpButton>
    </SoundPicker>
  );
}
