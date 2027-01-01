import { useKeyNames } from "../hooks/useKeys";
import { savingHelp, savingText } from "../logic/jobs";
import type { JobId, Saving } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  /** いまの文書の、長びいている保存。無ければ、何も出さない。 */
  saving: Saving | null;
  cancel: (job: JobId) => void;
}

/** 長びいている保存が書いている先と、やめるボタン。別の場所への保存は、上の帯の「Save As」。 */
export function SavingMark({ saving, cancel }: Props) {
  const { tooltipOf } = useKeyNames();
  if (saving === null) return null;
  return (
    <fieldset className="job" aria-label="長びいている保存">
      <span className="fit" title={savingHelp(saving)}>
        {savingText(saving)}
      </span>
      <OpButton
        operation="job_cancel"
        title={tooltipOf("job_cancel")}
        onClick={() => {
          cancel(saving.job);
        }}
      >
        やめる
      </OpButton>
    </fieldset>
  );
}
