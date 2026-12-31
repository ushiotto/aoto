import type { LapRow, TakeRow } from "../logic/takes";
import { OpButton } from "./OpButton";

interface Props {
  row: TakeRow;
  /** 選んである空のスロットに入れる。`lap` は、クリップにする周 (なければ、終わりまで録れた最後の周)。入れる先が無ければ null。 */
  recover: ((lap?: number) => void) | null;
  discard: (take: string) => void;
  /** 周の行を開いているか。 */
  open: boolean;
  toggle: () => void;
}

/** 一覧の、テイク 1 つ。周が 2 つ以上あれば、開いて選べる。 */
export function TakeEntry({ row, recover, discard, open, toggle }: Props) {
  const { take, name, detail, notes, free, laps, lapCount, unlisted } = row;
  return (
    <>
      <li>
        <div className="recovery-entry">
          <strong className="fit" title={`${name} (${take})`}>
            {name}
          </strong>
          <span>{detail}</span>
          {notes.length > 0 && <span className="error">{notes.join(" · ")}</span>}
        </div>
        {laps.length > 0 && (
          <OpButton
            operation="laps_open"
            aria-label={`${name} の周`}
            aria-expanded={open}
            title="どの周をクリップにするかを選ぶ"
            onClick={toggle}
          >
            {lapCount} 周{open ? "" : "…"}
          </OpButton>
        )}
        <Recover name={name} free={free} recover={recover} />
        <DiscardTake
          name={name}
          free={free}
          ask={() => {
            discard(take);
          }}
        />
      </li>
      {open && unlisted !== null && (
        <li className="lap">
          <div className="recovery-entry dim">{unlisted}</div>
        </li>
      )}
      {open && laps.map((lap) => <Lap key={lap.number} lap={lap} name={name} recover={recover} />)}
    </>
  );
}

function Lap({ lap, name, recover }: { lap: LapRow; name: string; recover: Props["recover"] }) {
  return (
    <li className="lap">
      <div className="recovery-entry">
        <span>{lap.detail}</span>
      </div>
      <Recover
        name={`${name} の ${lap.number} 周め`}
        free
        recover={
          recover &&
          (() => {
            recover(lap.number);
          })
        }
      />
    </li>
  );
}

function Recover({ name, free, recover }: { name: string; free: boolean; recover: (() => void) | null }) {
  return (
    <OpButton
      operation="take_recover"
      aria-label={`${name} をスロットに入れる`}
      title={recover === null ? "入れる先の、空のスロットが選ばれていません" : "選んである空のスロットに入れる"}
      disabled={recover === null || !free}
      onClick={() => recover?.()}
    >
      入れる
    </OpButton>
  );
}

export function DiscardTake({ name, free, ask }: { name: string; free: boolean; ask: () => void }) {
  return (
    <OpButton operation="take_discard" aria-label={`${name} を捨てる`} disabled={!free} onClick={ask}>
      捨てる…
    </OpButton>
  );
}
