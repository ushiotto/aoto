import type { AssetActions } from "../hooks/useAssets";
import { usePanel } from "../hooks/usePanel";
import type { Turning } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { assetOf, formatText, type Source } from "../logic/sampler";
import type { Track, View } from "../types";
import { OpButton } from "./OpButton";
import { SamplePicker } from "./SamplePicker";
import { SoundProblem, SoundState } from "./SoundState";
import { Waveform } from "./Waveform";

interface Props {
  view: View;
  track: Track;
  /** 画面に出す値のサンプラー (動かしている値も入っている)。 */
  sampler: Source;
  assets: AssetActions;
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  run: (action: Action) => void;
}

/** サンプラーの音: 名前と形式、読み込みの状態とできること、選ぶ欄、波形。 */
export function SamplerFace({ view, track, sampler, assets, turning, prefix, run }: Props) {
  const { open, id, opener, show, close, toggle } = usePanel();
  const asset = assetOf(view.project, sampler.sample);
  return (
    <section className="sampler" aria-label={`${prefix} の音`}>
      <div className="sample-head">
        <strong className="fit" title={asset?.source.name}>
          {asset?.source.name ?? "音を選んでいない"}
        </strong>
        <OpButton
          ref={opener}
          operation="sample_open"
          aria-expanded={open}
          aria-controls={open ? id : undefined}
          title={open ? "音を選ぶ欄を閉じる (Esc)" : "プロジェクトの音声ファイルから選ぶ・取り込む・外す"}
          onClick={toggle}
        >
          音を選ぶ…
        </OpButton>
      </div>
      {asset === null ? (
        <p className="wave-note">音を選ぶまで、このトラックは鳴りません</p>
      ) : (
        <>
          <p className="wave-note">{formatText(asset.source)}</p>
          <SoundState view={view} asset={asset} assets={assets} choose={show} />
        </>
      )}
      <SoundProblem view={view} assets={assets} />
      {open && (
        <SamplePicker id={id} view={view} track={track} chosen={asset} assets={assets} run={run} close={close} />
      )}
      {asset !== null && <Waveform view={view} sampler={sampler} asset={asset} turning={turning} prefix={prefix} />}
    </section>
  );
}
