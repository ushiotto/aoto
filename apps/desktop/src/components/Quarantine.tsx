import type { AssetActions } from "../hooks/useAssets";
import { restoring } from "../logic/assets";
import { quarantineRows } from "../logic/housekeeping";
import type { AssetReport, View } from "../types";
import { FileNames } from "./FileNames";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  report: AssetReport;
  now: number;
  assets: Pick<AssetActions, "tidy">;
}

/** いま隔離にあるもの: フォルダごとに、いつ・なぜ・いくつと、戻すボタン。なければ、何も出さない。 */
export function Quarantine({ view, report, now, assets }: Props) {
  const rows = quarantineRows(report, now);
  if (rows.length === 0) return null;
  return (
    <ul className="recovery-list" aria-label="隔離にあるファイル">
      {rows.map(({ folder, text, fate, files }) => (
        <li key={folder}>
          <div className="recovery-entry">
            <FileNames summary={text} files={files} />
            <span className="dim">{fate}</span>
          </div>
          <OpButton
            operation="asset_restore"
            aria-label={`${text} を戻す`}
            title="このフォルダのファイルを、もとの場所に戻す"
            onClick={() => {
              assets.tidy(view, restoring(folder));
            }}
          >
            戻す
          </OpButton>
        </li>
      ))}
    </ul>
  );
}
