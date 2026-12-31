import type { Action } from "../logic/action";
import { changesOf } from "../logic/songSignature";
import { signatureAtStart } from "../logic/timed";
import { setDenominator, stepNumerator } from "../logic/transport";
import type { Project } from "../types";
import { Signature } from "./Signature";

interface Props {
  project: Project;
  run: (action: Action) => void;
}

/** 曲の頭の拍子。途中で変わる曲では、いま鳴っている拍子に見えないように、どこの拍子かを言う。 */
export function StartSignature({ project, run }: Props) {
  return (
    <>
      {changesOf(project).length > 0 && <span className="dim signature-where">曲の頭</span>}
      <Signature
        signature={signatureAtStart(project)}
        label="拍子"
        operations={{ down: "signature_down", up: "signature_up" }}
        step={(direction) => {
          run(stepNumerator(direction));
        }}
        choose={(denominator) => {
          run(setDenominator(denominator));
        }}
      />
    </>
  );
}
