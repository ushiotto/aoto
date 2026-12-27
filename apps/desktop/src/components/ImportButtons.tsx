import type { Found } from "../hooks/useFound";
import { OpButton } from "./OpButton";

/** 選んだ音を取り込むボタン。行き先 1 つに 1 つで、どこへ入るかを、押す前に名前で言う。 */
export function ImportButtons({ found: { list, targets, told, why, start } }: { found: Found }) {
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
            disabled={why !== null}
            title={why ?? target.title}
            onClick={() => {
              // 入れるとスロットが埋まり、押したボタンは消える。
              list.land();
              start(target);
            }}
          >
            {target.label}
          </OpButton>
        ))}
      </fieldset>
    </>
  );
}
