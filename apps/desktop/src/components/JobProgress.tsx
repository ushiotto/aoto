import { useKeyNames } from "../hooks/useKeys";
import { jobName, jobText } from "../logic/jobs";
import type { Job, JobId } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  /** いま進んでいる仕事 (画面が始めたものとは限らない)。無ければ、何も出さない。 */
  job: Job | null;
  cancel: (job: JobId) => void;
}

/** 進んでいる仕事の進み具合と、やめるボタン。下の帯と、仕事を待っているダイアログに出す。 */
export function JobProgress({ job, cancel }: Props) {
  const { tooltipOf } = useKeyNames();
  if (job === null) return null;
  const text = jobText(job);
  return (
    <fieldset className="job" aria-label={jobName(job)}>
      <span className="fit" title={text}>
        {text}
      </span>
      <OpButton
        operation="job_cancel"
        title={tooltipOf("job_cancel")}
        disabled={job.state !== "running"}
        onClick={() => {
          cancel(job.id);
        }}
      >
        やめる
      </OpButton>
    </fieldset>
  );
}
