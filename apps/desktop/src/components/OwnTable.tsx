import type { ComponentProps } from "react";
import { tableOutlineOf, useTableOutline } from "../hooks/useOutline";
import { usePanel } from "../hooks/usePanel";
import { assetOf, chooseTable, clearTable, cyclesText, TABLE_FORM, type Source } from "../logic/sampler";
import type { ScreenCommand } from "../logic/action";
import { OpButton } from "./OpButton";
import { SamplePicker } from "./SamplePicker";
import { SoundProblem, SoundState } from "./SoundState";
import { TableCutter } from "./TableCutter";
import { WaveTableFace } from "./WaveTableFace";

interface Props extends Pick<ComponentProps<typeof TableCutter>, "view" | "track" | "assets" | "prefix"> {
  source: Source;
  run: (command: ScreenCommand) => void;
}

/** ウェーブテーブルの表にした音声ファイル: 名前と波形の数、読み込みの状態とできること、選ぶ欄、波形 1 周期。 */
export function OwnTable({ view, track, source, assets, prefix, run }: Props) {
  const { open, id, opener, show, close, toggle } = usePanel();
  const cutter = usePanel();
  const asset = assetOf(view.project, source.table);
  const outline = useTableOutline(asset && tableOutlineOf(view, asset));
  return (
    <section className="sampler" aria-label={`${prefix} の表`}>
      <div className="sample-head">
        <strong className="fit" title={asset?.source.name}>
          {asset?.source.name ?? "表のファイルを選んでいない"}
        </strong>
        <OpButton
          ref={opener}
          operation="table_open"
          aria-expanded={open}
          aria-controls={open ? id : undefined}
          title={open ? "表のファイルを選ぶ欄を閉じる (Esc)" : "プロジェクトの音声ファイルから選ぶ・取り込む・外す"}
          onClick={() => {
            cutter.close();
            toggle();
          }}
        >
          表を選ぶ…
        </OpButton>
        <OpButton
          ref={cutter.opener}
          operation="table_cut_open"
          aria-expanded={cutter.open}
          aria-controls={cutter.open ? cutter.id : undefined}
          title={cutter.open ? "音から切る欄を閉じる (Esc)" : "録った音などから、表を切り出す"}
          onClick={() => {
            close();
            cutter.toggle();
          }}
        >
          音から切る…
        </OpButton>
      </div>
      {asset === null ? (
        <p className="wave-note">表を選ぶまで、このトラックは鳴りません。{TABLE_FORM}の WAV を使います</p>
      ) : (
        <>
          <p className="wave-note">{cyclesText(asset.source)}</p>
          <SoundState view={view} asset={asset} form="table" assets={assets} choose={show} />
        </>
      )}
      <SoundProblem view={view} assets={assets} />
      {open && (
        <SamplePicker
          id={id}
          view={view}
          chosen={asset}
          assets={assets}
          picking={{
            operations: { choose: "table_choose", clear: "table_clear" },
            choose: (chosen) => {
              run(chooseTable(track, chosen));
            },
            clear: () => {
              run(clearTable(track));
            },
          }}
          close={close}
        />
      )}
      {cutter.open && (
        <TableCutter
          key={track.id}
          id={cutter.id}
          view={view}
          track={track}
          assets={assets}
          prefix={prefix}
          close={cutter.close}
        />
      )}
      {asset !== null && <WaveTableFace source={source} own={outline?.waves} prefix={prefix} />}
    </section>
  );
}
