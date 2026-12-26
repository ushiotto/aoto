import { useId, useRef, useState } from "react";
import { problemIn, type AssetActions } from "../hooks/useAssets";
import type { Turning } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { assetOf, formatText, type Source } from "../logic/sampler";
import { sampleNote, type SampleRemedy } from "../logic/sampleState";
import type { Asset, Track, View } from "../types";
import { OpButton } from "./OpButton";
import { SamplePicker } from "./SamplePicker";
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
  const [open, setOpen] = useState(false);
  const panel = useId();
  const opener = useRef<HTMLButtonElement>(null);
  const asset = assetOf(view.project, sampler.sample);
  const problem = problemIn(assets, view);
  /** 選ぶ欄を閉じる。フォーカスが欄の中にあったら、開いたボタンへ戻す。 */
  const close = () => {
    const inside = document.activeElement?.closest(".sample-picker") ?? null;
    if (inside !== null) opener.current?.focus();
    setOpen(false);
  };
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
          aria-controls={open ? panel : undefined}
          title={open ? "音を選ぶ欄を閉じる (Esc)" : "プロジェクトの音声ファイルから選ぶ・取り込む・外す"}
          onClick={() => {
            if (open) close();
            else setOpen(true);
          }}
        >
          音を選ぶ…
        </OpButton>
      </div>
      {asset === null ? (
        <p className="wave-note">音を選ぶまで、このトラックは鳴りません</p>
      ) : (
        <>
          <p className="wave-note">{formatText(asset.source)}</p>
          <State
            view={view}
            asset={asset}
            assets={assets}
            choose={() => {
              setOpen(true);
            }}
          />
        </>
      )}
      {problem !== null && (
        <div className="sample-state error" role="alert">
          {problem}
        </div>
      )}
      {open && (
        <SamplePicker id={panel} view={view} track={track} chosen={asset} assets={assets} run={run} close={close} />
      )}
      {asset !== null && <Waveform view={view} sampler={sampler} asset={asset} turning={turning} prefix={prefix} />}
    </section>
  );
}

interface StateProps extends Pick<Props, "view" | "assets"> {
  asset: Asset;
  choose: () => void;
}

/** 読み込みの状態の説明と、できることのボタン。鳴らせて、言うことが無ければ、何も出さない。 */
function State({ view, asset, assets, choose }: StateProps) {
  const note = sampleNote(view, asset.id);
  if (note === null) return null;
  const buttons: Readonly<Record<SampleRemedy, () => void>> = {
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
  return (
    <div className="sample-state">
      <output className={note.stuck ? "error" : undefined}>{note.text}</output>
      {note.remedies.map((remedy) => (
        <OpButton key={remedy} operation={REMEDIES[remedy].operation} onClick={buttons[remedy]}>
          {REMEDIES[remedy].label}
        </OpButton>
      ))}
    </div>
  );
}

const REMEDIES = {
  locate: { operation: "asset_locate", label: "探す…" },
  verify: { operation: "asset_verify", label: "確かめ直す" },
  choose: { operation: "sample_open", label: "別の音を選ぶ…" },
  list: { operation: "assets_open", label: "足りないファイル…" },
} as const;
