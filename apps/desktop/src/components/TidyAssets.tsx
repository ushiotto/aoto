import type { AssetActions } from "../hooks/useAssets";
import { useBound } from "../hooks/useBound";
import { useNow } from "../hooks/useNow";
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
import type { AssetFile, AssetReport, View } from "../types";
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

/** 期限の来たものも消してよいかの問い: どの答えの、どのファイルのことか。 */
interface Question {
  about: AssetReport;
  due: readonly AssetFile[];
}

function Findings({ view, report, assets }: Pick<Props, "view" | "assets"> & { report: AssetReport }) {
  const [now, look] = useNow();
  // 尋ねるのは、いま見えている答えについて。調べ直したら、問いも終わる。
  const [asking, setAsking] = useBound<Question>((held) => (held.about === report ? held : null));
  const unused = unusedIn(report);
  /** 押したときに期限の来ているものが、もう尋ねたものだけなら、隔離する。ほかにもあれば、それを言って尋ねる。 */
  const purge = (asked: readonly AssetFile[]) => {
    const due = dueFiles(report, look());
    if (due.length > asked.length) {
      setAsking({ about: report, due });
      return;
    }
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
            disabled={unused.length === 0 && dueFiles(report, now).length === 0}
            title="いま使われていないと確かめ直したものだけを、隔離のフォルダに移す"
            onClick={() => {
              purge([]);
            }}
          >
            隔離する
          </OpButton>
          <span className="dim">{KEPT_DAYS} 日のあいだは、消さずに取っておき、ここから戻せる</span>
        </div>
      ) : (
        <PurgeConfirm
          due={asking.due}
          confirm={() => {
            purge(asking.due);
          }}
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
