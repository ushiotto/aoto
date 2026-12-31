import { useId } from "react";
import type { SoundFiles } from "../hooks/useSoundFiles";
import { useTableCut } from "../hooks/useTableCut";
import { chosenAsset, marksText, soundName } from "../logic/tableCut";
import { rangeOf } from "../logic/tableRange";
import type { Track, View } from "../types";
import { CutFields } from "./CutFields";
import { CutWave } from "./CutWave";
import { OpButton } from "./OpButton";
import { SoundPicker } from "./SoundPicker";

interface Props {
  id: string;
  view: View;
  track: Track;
  assets: SoundFiles;
  prefix: string;
  close: () => void;
}

/** 音から表を切る欄: 切る音、切り方、切るところの印。切っても閉じない (続けて切り直して、聞き比べる)。 */
export function TableCutter({ id, view, track, assets, prefix, close }: Props) {
  const { choices, choose, report, stale, waits, said, cut, pickFile } = useTableCut(view, track, assets.tables);
  const why = useId();
  const { source } = choices;
  const range = report && rangeOf(choices, { frames: report.frames, rate: report.sample_rate });
  return (
    <div id={id} className="table-cutter">
      <SoundPicker
        view={view}
        chosen={chosenAsset(view, source)}
        assets={assets}
        operation="table_cut_choose"
        choose={(asset) => {
          choose({ source: { type: "asset", asset: { id: asset.id } } });
        }}
        close={close}
      >
        <OpButton
          operation="table_cut_file"
          title="プロジェクトに取り込んでいない WAV から切る (もとの音は、取り込まない)"
          onClick={pickFile}
        >
          ファイルから…
        </OpButton>
      </SoundPicker>
      {source !== null && (
        <>
          {/* プロジェクトの音は、上の一覧で分かる。 */}
          {source.type === "file" && <strong className="fit cut-sound">{soundName(source.path)}</strong>}
          <CutFields view={view} choices={choices} range={range} choose={choose} prefix={prefix} />
          {report !== null && (
            <CutWave report={report} stale={stale} choices={choices} choose={choose} prefix={prefix} />
          )}
        </>
      )}
      <div className="sample-actions">
        <OpButton
          operation="table_cut"
          disabled={waits !== null}
          aria-describedby={why}
          title={waits ?? "切った表をプロジェクトに入れ、このトラックで鳴らす (1 回の Undo で戻る)"}
          onClick={cut}
        >
          切って鳴らす
        </OpButton>
        <output id={why} className="cut-said">
          {waits ?? (report === null ? null : marksText(report))}
        </output>
      </div>
      {said !== null && (
        <p className="error" role="alert">
          {said}
        </p>
      )}
    </div>
  );
}
