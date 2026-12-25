import type { ReactNode } from "react";
import type { AssetActions } from "../hooks/useAssets";
import { useMore } from "../hooks/useMore";
import { assetRows, type AssetRow } from "../logic/assets";
import type { View } from "../types";
import { Dialog, type DialogChoice } from "./Dialog";
import { OpButton } from "./OpButton";

type Choosing = "verify" | "close";
const BUTTONS: readonly DialogChoice<Choosing>[] = [
  { choice: "verify", operation: "asset_verify", label: "中身を確かめる", primary: false, apart: true },
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: true },
];

interface Props {
  view: View;
  assets: AssetActions;
  /** 進んでいる仕事 (取り込み・確認) の進み具合と、やめるボタン。 */
  progress: ReactNode;
}

/** プロジェクトの音声ファイルの一覧: 使えないものが先。探す・差し替える・中身まで確かめる。 */
export function AssetsDialog({ view, assets, progress }: Props) {
  const rows = assetRows(view, assets.verified);
  const more = useMore<HTMLUListElement>(rows.length);
  return (
    <Dialog
      title="音声ファイル"
      buttons={BUTTONS}
      escape="close"
      onChoose={(choice) => {
        if (choice === "verify") assets.verify();
        else assets.show(false);
      }}
    >
      {view.asset_folder !== undefined && <p className="dim">フォルダ: {view.asset_folder}</p>}
      {rows.length === 0 ? (
        <p>このプロジェクトは、音声ファイルを使っていません</p>
      ) : (
        <ul {...more} className="recovery-list" aria-label="プロジェクトの音声ファイル">
          {rows.map((row) => (
            <AssetEntry key={row.asset.id} row={row} locate={assets.locate} />
          ))}
        </ul>
      )}
      {view.asset_help !== undefined && <p className="asset-help dim">{view.asset_help}</p>}
      {assets.problem !== null && (
        <p className="error" role="alert">
          {assets.problem}
        </p>
      )}
      {progress}
    </Dialog>
  );
}

function AssetEntry({
  row: { asset, detail, state, broken },
  locate,
}: {
  row: AssetRow;
  locate: AssetActions["locate"];
}) {
  const { name } = asset.source;
  return (
    <li>
      <div className="recovery-entry">
        <strong className="fit" title={name}>
          {name}
        </strong>
        <span className="dim">{detail}</span>
        <span className={broken ? "error" : undefined}>{state}</span>
      </div>
      {broken && (
        <OpButton
          operation="asset_locate"
          aria-label={`${name} を探す`}
          title="同じ中身のファイルを選ぶ (場所と名前は問わない)"
          onClick={() => {
            locate(asset, false);
          }}
        >
          探す…
        </OpButton>
      )}
      <OpButton
        operation="asset_swap"
        aria-label={`${name} を差し替える`}
        title="中身の違うファイルに差し替える (使っているサンプラーすべてに効く)"
        onClick={() => {
          locate(asset, true);
        }}
      >
        差し替える…
      </OpButton>
    </li>
  );
}
