import type { AssetActions } from "../hooks/useAssets";
import type { Action } from "../logic/action";
import { removeAsset, restoring, type AssetRow } from "../logic/assets";
import { folderHolding, housekeepingFor, type Housekeeping } from "../logic/housekeeping";
import { fileIn } from "../logic/soundIndex";
import type { View } from "../types";
import { OpButton } from "./OpButton";
import { WhyButton } from "./WhyButton";

interface Props {
  view: View;
  row: AssetRow;
  tidied: Housekeeping | null;
  assets: Pick<AssetActions, "locate" | "tidy">;
  run: (action: Action) => void;
}

/** 音声ファイル 1 つの行: 状態と、探す・隔離から戻す (使えないとき)、差し替える、外す。 */
export function AssetEntry({ view, row, tidied, assets, run }: Props) {
  const { asset, detail, state, broken, whyKept } = row;
  const { name } = asset.source;
  const report = housekeepingFor(tidied, view)?.report;
  const file = fileIn(view.asset_files, asset.id)?.file ?? null;
  const folder = broken && report !== undefined ? folderHolding(report, file) : null;
  return (
    <li>
      <div className="recovery-entry">
        <strong className="fit" title={name}>
          {name}
        </strong>
        <span className="dim">{detail}</span>
        <span className={broken ? "error" : undefined}>
          {state}
          {folder !== null && "。隔離にある"}
        </span>
      </div>
      {folder !== null && (
        <OpButton
          operation="asset_restore"
          aria-label={`${name} を隔離から戻す`}
          title="入っている隔離のフォルダごと、もとの場所に戻す"
          onClick={() => {
            assets.tidy(view, restoring(folder));
          }}
        >
          隔離から戻す
        </OpButton>
      )}
      {broken && (
        <OpButton
          operation="asset_locate"
          aria-label={`${name} を探す`}
          title="同じ中身のファイルを選ぶ (場所と名前は問わない)"
          onClick={() => {
            assets.locate(view, asset, false);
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
          assets.locate(view, asset, true);
        }}
      >
        差し替える…
      </OpButton>
      <WhyButton
        operation="asset_remove"
        aria-label={`${name} を外す`}
        title="一覧から外す (ファイルは消えない。Undo で戻る)"
        why={whyKept}
        onClick={() => {
          run(removeAsset(asset));
        }}
      >
        外す
      </WhyButton>
    </li>
  );
}
