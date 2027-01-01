import type { SessionState } from "../logic/report";
import type { JobId } from "../types";
import { JobProgress } from "./JobProgress";
import { SavingMark } from "./SavingMark";

interface Props {
  status: Pick<SessionState, "job" | "scan" | "saving" | "browser">;
  cancel: (job: JobId) => void;
}

/** 下の帯の、進んでいるもの: 長びいている保存、仕事、音のフォルダの確認 (音を探す欄が開いていれば、そちらに出る)。 */
export function RunningJobs({ status, cancel }: Props) {
  return (
    <>
      <SavingMark saving={status.saving} cancel={cancel} />
      <JobProgress job={status.job} cancel={cancel} />
      <JobProgress job={status.browser ? null : status.scan} cancel={cancel} />
    </>
  );
}
