import { useId, type ReactNode } from "react";
import type { Pads } from "../hooks/usePads";
import { landingOn, padAttribute, type PadLanding, type PadPlace } from "../logic/foundPads";
import { CELLS, padsOutside, type PadCell } from "../logic/padGrid";
import { noteName } from "../logic/rollMath";
import type { Track } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  pads: Pads;
  /** 読み上げの名前の頭 (どのトラックの、何か)。 */
  prefix: string;
  /** 見つけた音を運んでいるなら、その下のマス。 */
  landing?: PadLanding | null;
  /** ページのボタンのあいだに置くもの。書かなければ、見えているノートの範囲。 */
  middle?: ReactNode;
}

/** パッドの 4×4。いちばん低い音が左下。フォーカスは、マス目が 1 つだけ持つ。 */
export function PadGrid({ track, pads, prefix, landing = null, middle }: Props) {
  const id = useId();
  const { lowest, cells, pick, keys, higher, lower, choice } = pads;
  const { below, above } = padsOutside(track, lowest);
  return (
    <div className="pad-board">
      <div
        {...keys}
        className="pad-grid"
        // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <select> では、4×4 に並べられない
        role="listbox"
        aria-label={`${prefix} のパッド`}
        aria-activedescendant={`${id}-${String(choice.note)}`}
        tabIndex={0}
      >
        {cells.map((cell) => (
          <Cell
            key={cell.note}
            id={`${id}-${String(cell.note)}`}
            cell={cell}
            place={{ track: track.id, note: cell.note, pad: cell.pad }}
            mark={landingOn(landing, track.id, cell.note)}
            press={() => {
              pick(cell.note);
            }}
          />
        ))}
      </div>
      <div className="pad-pages">
        <OpButton
          operation="pads_lower"
          disabled={lowest === 0}
          title="低いほうの 16 個を見せる"
          aria-label={`低いほうの 16 個を見せる (パッド ${String(below)} 枚)`}
          onClick={lower}
        >
          ▼ {below}
        </OpButton>
        {middle ?? (
          <span className="dim">
            {noteName(lowest)}–{noteName(lowest + CELLS - 1)}
          </span>
        )}
        <OpButton
          operation="pads_higher"
          disabled={lowest === 128 - CELLS}
          title="高いほうの 16 個を見せる"
          aria-label={`高いほうの 16 個を見せる (パッド ${String(above)} 枚)`}
          onClick={higher}
        >
          ▲ {above}
        </OpButton>
      </div>
    </div>
  );
}

interface CellProps {
  id: string;
  cell: PadCell;
  place: PadPlace;
  mark: ReturnType<typeof landingOn>;
  press: () => void;
}

function Cell({ id, cell, place, mark, press }: CellProps) {
  const { key, name, group, exit, trouble, layers, chosen, words } = cell;
  const look = ["pad-cell", name === null ? "empty" : "", trouble === null ? "" : "silent", mark ?? ""];
  return (
    <OpButton
      operation="pad_choose"
      {...padAttribute(place)}
      id={id}
      className={look.filter(Boolean).join(" ")}
      title={words}
      aria-label={words}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <option> は <select> の中だけのもの
      role="option"
      aria-selected={chosen}
      tabIndex={-1}
      onClick={(e) => {
        press();
        // フォーカスは、マス目に置く: 続けて矢印と Enter が効く。
        e.currentTarget.parentElement?.focus();
      }}
    >
      <span className="fit">{name ?? ""}</span>
      <span className="pad-marks">
        <span>{key}</span>
        {layers > 1 && <span>×{layers}</span>}
        {group > 0 && <span>組{group}</span>}
        {exit !== null && <span>{exit}</span>}
      </span>
      {trouble !== null && <span className="pad-trouble fit">{trouble}</span>}
    </OpButton>
  );
}
