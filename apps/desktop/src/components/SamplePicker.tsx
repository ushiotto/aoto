import type { AssetActions } from "../hooks/useAssets";
import type { Action } from "../logic/action";
import { chooseSample, clearSample } from "../logic/sampler";
import type { Asset, Track, View } from "../types";
import { OpButton } from "./OpButton";
import { SoundPicker } from "./SoundPicker";

interface Props {
  id: string;
  view: View;
  track: Track;
  /** いま選んでいる音。 */
  chosen: Asset | null;
  assets: AssetActions;
  run: (action: Action) => void;
  close: () => void;
}

/**
 * サンプラーの音を選ぶ欄: プロジェクトの音声ファイルの一覧と検索、取り込み、外す。選んでも閉じない (続けて聞き比べる)。
 * 取り込んだだけでは、選ばない: 1 回の操作は、依頼 1 つ。取り込んだものは、一覧の先頭に出る。
 */
export function SamplePicker({ id, view, track, chosen, assets, run, close }: Props) {
  return (
    <SoundPicker
      id={id}
      view={view}
      chosen={chosen}
      assets={assets}
      operation="sample_choose"
      choose={(asset) => {
        run(chooseSample(track, asset));
      }}
      close={close}
    >
      <OpButton
        operation="sample_clear"
        disabled={chosen === null}
        title="音を外す (音声ファイルは、プロジェクトに残る)"
        onClick={() => {
          run(clearSample(track));
        }}
      >
        外す
      </OpButton>
    </SoundPicker>
  );
}
