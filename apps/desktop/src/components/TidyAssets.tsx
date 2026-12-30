import type { AssetActions } from "../hooks/useAssets";
import { useBound } from "../hooks/useBound";
import { useOpenedAt } from "../hooks/useOpenedAt";
import { PURGE, UNUSED } from "../logic/assets";
import {
  amountText,
  doneTexts,
  dueFiles,
  housekeepingFor,
  KEPT_DAYS,
  unusedIn,
  type Housekeeping,
} from "../logic/housekeeping";
import type { AssetReport, View } from "../types";
import { FileNames } from "./FileNames";
import { OpButton } from "./OpButton";
import { PurgeConfirm } from "./PurgeConfirm";
import { Quarantine } from "./Quarantine";

interface Props {
  view: View;
  tidied: Housekeeping | null;
  assets: Pick<AssetActions, "tidy">;
}

/** 音声ファイルの片づけ: 使われていないファイルを調べて、隔離し、戻す。調べるまでは、ボタンだけ。 */
export function TidyAssets({ view, tidied, assets }: Props) {
  const report = housekeepingFor(tidied, view)?.report;
  return (
    <section className="tidy" aria-label="音声ファイルの片づけ">
      <OpButton
        operation="asset_unused"
        title="どこからも使われていないファイルを、中身まで読んで調べる (何も変えない)"
        onClick={() => {
          assets.tidy(view, UNUSED);
        }}
      >
        使われていないファイルを調べる
      </OpButton>
      {report !== undefined && <Findings view={view} report={report} assets={assets} />}
    </section>
  );
}

function Findings({ view, report, assets }: Pick<Props, "view" | "assets"> & { report: AssetReport }) {
  const now = useOpenedAt();
  // 尋ねるのは、いま見えている答えについて。調べ直したら、問いも終わる。
  const [asking, setAsking] = useBound<AssetReport>((about) => (about === report ? about : null));
  const unused = unusedIn(report);
  const due = dueFiles(report, now);
  const purge = () => {
    setAsking(null);
    assets.tidy(view, PURGE);
  };
  return (
    <>
      {doneTexts(report).map((text) => (
        <output key={text}>{text}</output>
      ))}
      {unused.length === 0 ? (
        <p>使われていないファイルは、ありません</p>
      ) : (
        <FileNames summary={`使われていない ${amountText(unused)}`} files={unused.map(({ file }) => file)} />
      )}
      {asking === null ? (
        <div className="tidy-row">
          <OpButton
            operation="asset_purge"
            disabled={unused.length === 0 && due.length === 0}
            title="いま使われていないと確かめ直したものだけを、隔離のフォルダに移す"
            onClick={() => {
              if (due.length > 0) setAsking(report);
              else purge();
            }}
          >
            隔離する
          </OpButton>
          <span className="dim">{KEPT_DAYS} 日のあいだは、消さずに取っておき、ここから戻せる</span>
        </div>
      ) : (
        <PurgeConfirm
          due={due}
          confirm={purge}
          cancel={() => {
            setAsking(null);
          }}
        />
      )}
      {report.left.length > 0 && (
        <FileNames
          summary={`触らなかったもの ${report.left.length} 個`}
          files={report.left.map(({ file, reason }) => `${file}: ${reason}`)}
        />
      )}
      <Quarantine view={view} report={report} now={now} assets={assets} />
    </>
  );
}
