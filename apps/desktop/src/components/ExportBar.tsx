import type { ExportActions, ExportEnd } from "../hooks/useExport";
import { exportNews } from "../logic/exportReport";
import { tooltipOf } from "../logic/keyHelp";
import type { Job, JobId } from "../types";
import { JobProgress } from "./JobProgress";
import { OpButton } from "./OpButton";

interface Props {
  exports: Pick<ExportActions, "end" | "putAway">;
  /** 進んでいる書き出し (画面が始めたものとは限らない)。無ければ null。 */
  running: Job | null;
  cancel: (job: JobId) => void;
}

/**
 * 書き出しの帯: 進んでいるあいだは、進み具合と「やめる」。終わったら、片づけるまで、その結果。どちらも無ければ、何も出さない。
 * 下の帯には入れない: ほかの仕事や断りと重なると、最小の窓ではどれも読めなくなる。
 */
export function ExportBar({ exports: { end, putAway }, running, cancel }: Props) {
  if (end === null && running === null) return null;
  return (
    <section className="export-news" aria-label="音の書き出し">
      <JobProgress job={running} cancel={cancel} />
      {end !== null && <Told end={end} putAway={putAway} />}
    </section>
  );
}

function Told({ end, putAway }: { end: ExportEnd; putAway: () => void }) {
  const { text, notes, warnings } = exportNews(end);
  return (
    <>
      <output className="export-told">
        <span className="fit" title={end.out}>
          {text}
        </span>
        {notes.map((note) => (
          <span key={note} className="dim">
            {note}
          </span>
        ))}
        {warnings.map((warning) => (
          <span key={warning} className="error">
            {warning}
          </span>
        ))}
      </output>
      <OpButton
        operation="export_news_close"
        aria-label="書き出しの結果を片づける"
        title={tooltipOf("export_news_close")}
        onClick={putAway}
      >
        ×
      </OpButton>
    </>
  );
}
