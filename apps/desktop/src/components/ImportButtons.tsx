import type { FoundImport } from "../hooks/useFoundImport";
import type { FoundTarget } from "../logic/foundImport";
import type { SoundEntry } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  sound: SoundEntry;
  targets: readonly FoundTarget[];
  importing: FoundImport;
  /** この音を使えないと分かっていれば、そのわけ。 */
  lost: string | null;
  /** 押したあとの、フォーカスの行き先: 入れるとスロットが埋まり、押したボタンは消える。 */
  land: () => void;
}

/** 選んだ音を取り込むボタン。行き先 1 つに 1 つで、どこへ入るかを、押す前に名前で言う。 */
export function ImportButtons({ sound, targets, importing, lost, land }: Props) {
  const { told, start } = importing;
  return (
    <>
      {told?.bad === true && (
        <p className="error fit" role="alert" title={told.full}>
          {told.text}
        </p>
      )}
      {told?.bad === false && (
        <output className="dim fit" title={told.full}>
          {told.text}
        </output>
      )}
      {told === null && <span className="dim">取り込む先</span>}
      <fieldset className="found-targets" aria-label="取り込む行き先">
        {targets.map((target) => (
          <OpButton
            key={target.what}
            operation="sound_import"
            className="fit"
            disabled={lost !== null}
            title={lost ?? target.title}
            onClick={() => {
              land();
              start(sound, target);
            }}
          >
            {target.label}
          </OpButton>
        ))}
      </fieldset>
    </>
  );
}
