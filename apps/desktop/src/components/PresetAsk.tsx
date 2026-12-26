import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { ASK_OPERATIONS, askOf, type PresetStep } from "../logic/presetSteps";
import { OpButton } from "./OpButton";

interface Props {
  step: Extract<PresetStep, { do: "replace" | "delete" }>;
  /** 答えた。`go` なら、置き換える・消す。 */
  answer: (go: boolean) => void;
}

/**
 * プリセットを置き換える・消す前の確認。欄の中に、名前をすべて見せて出る。フォーカスは「戻る」に置き、「やめる」(Escape) を引き受ける。
 * ダブルクリックの 2 打目は、押したときには無かったボタンに当たるので、数えない。
 */
export function PresetAsk({ step, answer }: Props) {
  const back = useFocusOnMount<HTMLButtonElement>();
  const target = useKeyTarget({
    cancel: () => {
      answer(false);
    },
  });
  const { title, lines, buttons } = askOf(step);
  return (
    <div className="preset-ask" role="alertdialog" aria-label={title} {...target}>
      <strong>{title}</strong>
      {lines.map((line) => (
        <p key={line}>{line}</p>
      ))}
      <div className="preset-bar">
        {buttons.map(({ choice, label, primary }) => (
          <OpButton
            key={choice}
            ref={primary ? back : undefined}
            operation={ASK_OPERATIONS[step.do][choice]}
            onClick={(event) => {
              if (event.detail <= 1) answer(choice === "go");
            }}
          >
            {label}
          </OpButton>
        ))}
      </div>
    </div>
  );
}
