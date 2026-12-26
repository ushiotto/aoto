import { useState } from "react";
import type { AssetActions } from "../hooks/useAssets";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { useMore } from "../hooks/useMore";
import type { Action } from "../logic/action";
import { chooseSample, clearSample, formatText, searchAssets } from "../logic/sampler";
import type { Asset, Track, View } from "../types";
import { OpButton } from "./OpButton";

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
  const [typed, setTyped] = useState("");
  const all = view.project.assets ?? [];
  const found = searchAssets(all, typed);
  const search = useFocusOnMount<HTMLInputElement>();
  const more = useMore<HTMLUListElement>(found.length);
  /** 取り込めたら、探す文字を消す: 取り込んだものが、その名前に合わずに隠れない。 */
  const importFile = async () => {
    if (await assets.importFile(view)) setTyped("");
  };
  // 「やめる」(Escape) で、欄を閉じる。
  const target = useKeyTarget({ cancel: close });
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
                operation="sample_choose"
                aria-pressed={asset.id === chosen?.id}
                title={`${asset.source.name} — ${formatText(asset.source)}`}
                onClick={() => {
                  if (asset.id !== chosen?.id) run(chooseSample(track, asset));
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
          title="WAV を選んで、プロジェクトに取り込む"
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
      </div>
    </div>
  );
}
