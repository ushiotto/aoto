import { isNoteClip } from "../logic/clips";
import { keyArea } from "../logic/keyFocus";
import { GRID_HEIGHT, VELOCITY_HEIGHT } from "../logic/rollMath";
import type { ClipSummary, PlacedClipSummary } from "../types";

interface Props {
  clip: ClipSummary | PlacedClipSummary;
  /** 中身を読めない理由。 */
  unopened: string | null;
}

/**
 * 開いたクリップの中身を待つあいだの欄。届いた中身の欄と、キーの効く場所を同じにする: フォーカスは、消えた欄からここを通って、届いた欄へ移る。
 * 高さも、ノートの欄と同じだけ取っておく: 上のマス目が、伸びて縮んで、選んだスロットを隠さないように。
 */
export function ComingClip({ clip, unopened }: Props) {
  return (
    <section className="roll" tabIndex={-1} aria-busy {...keyArea(isNoteClip(clip) ? "roll" : "clip")}>
      <div className="roll-bar">
        {unopened !== null && (
          <output className="roll-empty dim" title={unopened}>
            {`クリップの中身を読めません。読み直しています: ${unopened}`}
          </output>
        )}
      </div>
      <div className="roll-room" style={{ height: GRID_HEIGHT }} />
      <div className="roll-room" style={{ height: VELOCITY_HEIGHT }} />
    </section>
  );
}
