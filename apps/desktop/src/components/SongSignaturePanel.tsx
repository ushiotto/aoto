import type { SignatureHand } from "../hooks/useSongSignature";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action } from "../logic/action";
import { moveChange, placeOf, removeChange, setChangeDenominator, stepChange } from "../logic/songSignature";
import type { Project, SignatureChange } from "../types";
import { OpButton } from "./OpButton";
import { Signature } from "./Signature";
import { ValueInput } from "./TextFields";

interface Props {
  project: Project;
  hand: SignatureHand;
  run: (action: Action) => void;
}

/** 開いている変化の欄。曲の行の下に、横 1 行で出る。 */
export function SongSignaturePanel({ project, hand, run }: Props) {
  const { open, close } = hand;
  return open && <Fields project={project} own={open} run={run} close={close} />;
}

interface FieldsProps extends Omit<Props, "hand"> {
  own: SignatureChange;
  close: () => void;
}

function Fields({ project, own, run, close }: FieldsProps) {
  // 「やめる」(Escape) で、欄を閉じる。
  const target = useKeyTarget({ cancel: close });
  const ref = useFocusOnMount<HTMLElement>();
  const { at, signature } = own;
  const { bar, text, on } = placeOf(project, own);
  return (
    <section
      ref={ref}
      tabIndex={-1}
      className="scene-follow-panel song-signature-panel"
      aria-label="拍子の変化の設定"
      {...target}
    >
      <strong>小節 {bar} からの拍子</strong>
      <Signature
        signature={signature}
        label="ここからの拍子"
        operations={{ down: "song_signature_down", up: "song_signature_up" }}
        step={(direction) => {
          run(stepChange(at, direction));
        }}
        choose={(denominator) => {
          run(setChangeDenominator(at, denominator));
        }}
      />
      <label title="小節:拍:tick か、曲の頭からの拍">
        位置{" "}
        <ValueInput
          label="拍子の変わる位置"
          value={text}
          on={on}
          read={(typed) => {
            const alone = moveChange(at, typed);
            return (
              alone &&
              ((ends) => {
                run({ alone, ...ends });
              })
            );
          }}
        />
      </label>
      <OpButton
        operation="song_signature_remove"
        onClick={() => {
          run(removeChange(at));
        }}
      >
        消す
      </OpButton>
      <OpButton operation="song_signature_close" className="panel-close" aria-label="欄を閉じる" onClick={close}>
        ×
      </OpButton>
    </section>
  );
}
