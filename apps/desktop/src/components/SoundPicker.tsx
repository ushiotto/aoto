import { useState, type ReactNode } from "react";
import type { AssetActions } from "../hooks/useAssets";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { useMore } from "../hooks/useMore";
import type { OperationId } from "../logic/keymap";
import { formatText, searchAssets } from "../logic/sampler";
import type { SlotIds } from "../logic/slots";
import type { Asset, View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  id?: string;
  view: View;
  /** いま選んでいる音。 */
  chosen: Asset | null;
  assets: AssetActions;
  /** 音を選ぶ操作の名前と、選んだときにすること。選んでいる音をもう 1 度押しても、呼ばない。 */
  operation: OperationId;
  choose: (asset: Asset) => void;
  /** 取り込んだ音を、そのまま置くスロット。無ければ、取り込むだけ。 */
  into?: SlotIds;
  /** 開いてすぐ、名前で探す欄にフォーカスを移し、「やめる」(Escape) で閉じる。無ければ、開いたままの欄。 */
  close?: () => void;
  /** ほかのボタン。 */
  children?: ReactNode;
}

/** プロジェクトの音声ファイルから音を選ぶ欄: 一覧と検索、取り込み。サンプラーも、空のスロットも、これを使う。 */
export function SoundPicker({ id, view, chosen, assets, operation, choose, into, close, children }: Props) {
  const [typed, setTyped] = useState("");
  const all = view.project.assets ?? [];
  const found = searchAssets(all, typed);
  const search = useFocusOnMount<HTMLInputElement>(close !== undefined);
  const more = useMore<HTMLUListElement>(found.length);
  /** 取り込めたら、探す文字を消す: 取り込んだものが、その名前に合わずに隠れない。 */
  const importFile = async () => {
    if (await assets.importFile(view, into)) setTyped("");
  };
  const target = useKeyTarget(close === undefined ? {} : { cancel: close }, { active: close !== undefined });
  return (
    <div id={id} className="sample-picker" {...target}>
      <input
        ref={search}
        type="text"
        className="sample-search"
        aria-label="音声ファイルを名前で探す"
        placeholder="名前で探す"
        value={typed}
        onChange={(e) => {
          setTyped(e.target.value);
        }}
      />
      {found.length > 0 ? (
        <ul {...more} className="sample-list" aria-label="プロジェクトの音声ファイル">
          {found.map((asset) => (
            <li key={asset.id}>
              <OpButton
                operation={operation}
                aria-pressed={asset.id === chosen?.id}
                title={`${asset.source.name} — ${formatText(asset.source)}`}
                onClick={() => {
                  if (asset.id !== chosen?.id) choose(asset);
                }}
              >
                <span className="fit">{asset.source.name}</span>
                <span className="sample-form">{formatText(asset.source)}</span>
              </OpButton>
            </li>
          ))}
        </ul>
      ) : (
        <p className="wave-note">
          {all.length === 0
            ? "音声ファイルがありません。WAV を取り込んでください"
            : "その名前の音声ファイルはありません"}
        </p>
      )}
      <div className="sample-actions">
        <OpButton
          operation="asset_import"
          title={
            into === undefined ? "WAV を選んで、プロジェクトに取り込む" : "WAV を選んで取り込み、このスロットに置く"
          }
          onClick={() => void importFile()}
        >
          取り込む…
        </OpButton>
        <OpButton
          operation="assets_open"
          title="プロジェクトの音声ファイルの一覧と、その状態"
          onClick={() => {
            assets.show(true);
          }}
        >
          一覧…
        </OpButton>
        {children}
      </div>
    </div>
  );
}
