import type { ExportActions } from "../hooks/useExport";
import { exportNews } from "../logic/exportReport";
import type { Job, JobId } from "../types";
import { JobNews } from "./JobNews";
import { JobProgress } from "./JobProgress";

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
      {end !== null && (
        <JobNews
          {...exportNews(end)}
          title={end.out}
          close={{ operation: "export_news_close", label: "書き出しの結果を片づける" }}
          putAway={putAway}
        />
      )}
    </section>
  );
}
