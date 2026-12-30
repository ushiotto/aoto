import type { ReactNode } from "react";
import { problemIn, type AssetActions } from "../hooks/useAssets";
import { useMore } from "../hooks/useMore";
import type { Action } from "../logic/action";
import { assetRows } from "../logic/assets";
import type { FileNotes } from "../logic/sessionFiles";
import type { View } from "../types";
import { AssetEntry } from "./AssetEntry";
import { Dialog, type DialogChoice } from "./Dialog";
import { TidyAssets } from "./TidyAssets";

type Choosing = "verify" | "close";
const BUTTONS: readonly DialogChoice<Choosing>[] = [
  { choice: "verify", operation: "asset_verify", label: "中身を確かめる", primary: false, apart: true },
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: true },
];

interface Props {
  view: View;
  /** 中身まで確かめた結果。 */
  checked: FileNotes["checked"];
  /** 片づけの答え。 */
  tidied: FileNotes["tidied"];
  assets: AssetActions;
  run: (action: Action) => void;
  /** 進んでいる仕事 (取り込み・確認) の進み具合と、やめるボタン。 */
  progress: ReactNode;
}

/** プロジェクトの音声ファイルの一覧: 使えないものが先。探す・差し替える・外す・中身まで確かめる。下に、使われていないファイルの片づけ。 */
export function AssetsDialog({ view, checked, tidied, assets, run, progress }: Props) {
  const rows = assetRows(view, checked);
  const problem = problemIn(assets, view);
  const more = useMore<HTMLUListElement>(rows.length);
  return (
    <Dialog
      title="音声ファイル"
      buttons={BUTTONS}
      escape="close"
      onChoose={(choice) => {
        if (choice === "verify") assets.verify(view);
        else assets.show(false);
      }}
    >
      {view.asset_folder !== undefined && <p className="dim">フォルダ: {view.asset_folder}</p>}
      {rows.length === 0 ? (
        <p>このプロジェクトは、音声ファイルを使っていません</p>
      ) : (
        <ul {...more} className="recovery-list" aria-label="プロジェクトの音声ファイル">
          {rows.map((row) => (
            <AssetEntry key={row.asset.id} view={view} row={row} tidied={tidied} assets={assets} run={run} />
          ))}
        </ul>
      )}
      {view.asset_help !== undefined && <p className="asset-help dim">{view.asset_help}</p>}
      <TidyAssets view={view} tidied={tidied} assets={assets} />
      {problem !== null && (
        <p className="error" role="alert">
          {problem}
        </p>
      )}
      {progress}
    </Dialog>
  );
}
