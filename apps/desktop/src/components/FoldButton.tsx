import type { StripFold } from "../hooks/useStripFold";
import { OpButton } from "./OpButton";

export interface Folding {
  fold: StripFold;
}

/** すべてのトラックの、帯の音作りのつまみをたたむ・出すボタン。 */
export function FoldButton({ fold }: Folding) {
  return (
    <div className="param">
      <span className="dim">Sound</span>
      <OpButton
        operation="strip_fold"
        className="switch fold"
        aria-label="トラックの音作りのつまみ"
        aria-expanded={!fold.folded}
        title={
          fold.folded
            ? "トラックの音作りのつまみ (音源〜レゾナンス) を出す"
            : "トラックの音作りのつまみをたたむ (デバイスチェーンの欄では、いつでも動かせる)"
        }
        onClick={fold.toggle}
      >
        {fold.folded ? "Show" : "Hide"}
      </OpButton>
    </div>
  );
}
