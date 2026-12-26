import type { ReactNode } from "react";
import { useBound } from "../hooks/useBound";
import { useMore } from "../hooks/useMore";
import type { TakeActions } from "../hooks/useTakes";
import type { Slot } from "../logic/slots";
import {
  DISCARD_OPERATIONS,
  discardDialog,
  discarding,
  landing,
  stillAsked,
  takeRows,
  type Discarding,
  type TakeRow,
} from "../logic/takes";
import type { TakeList, View } from "../types";
import { Ask } from "./Ask";
import { Dialog, type DialogChoice } from "./Dialog";
import { OpButton } from "./OpButton";

const BUTTONS: readonly DialogChoice<"close">[] = [
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: true },
];

interface Props {
  view: View;
  /** 選んであるスロット。空なら、テイクをそこに入れられる。 */
  selected: Slot | null;
  takes: TakeActions;
  /** 進んでいる仕事 (一覧の読み、取り込み) の進み具合と、やめるボタン。 */
  progress: ReactNode;
}

/** 置いてあるテイクの一覧: 選んである空のスロットに入れる・捨てる (どのテイクかを見せて尋ねてから)。 */
export function TakesDialog({ view, selected, takes, progress }: Props) {
  const { list, problem } = takes;
  const [asked, ask] = useBound<Discarding>((held) => stillAsked(held, list));
  if (asked !== null) {
    return (
      <Ask
        dialog={discardDialog(asked)}
        operations={DISCARD_OPERATIONS}
        choose={(choice) => {
          if (choice === "discard") takes.perform(view, { op: "take_discard", take: asked.take });
          ask(null);
        }}
        progress={null}
      />
    );
  }
  return (
    <Dialog
      title="録ったテイク"
      buttons={BUTTONS}
      escape="close"
      onChoose={() => {
        takes.show(false);
      }}
    >
      {list === null ? (
        problem === null && <p className="dim">読んでいます…</p>
      ) : (
        <Rows
          view={view}
          list={list}
          selected={selected}
          takes={takes}
          discard={(take) => {
            ask(discarding(list, take));
          }}
        />
      )}
      {problem !== null && (
        <p className="error" role="alert">
          {problem}
        </p>
      )}
      {progress}
    </Dialog>
  );
}

interface RowsProps extends Omit<Props, "progress"> {
  list: TakeList;
  discard: (take: string) => void;
}

function Rows({ view, list, selected, takes, discard }: RowsProps) {
  const { takes: rows, unreadable, total } = takeRows(list);
  const target = landing(view, selected);
  const count = rows.length + unreadable.length;
  const more = useMore<HTMLUListElement>(count);
  if (count === 0) return <p>テイクはありません</p>;
  return (
    <>
      <p>{total}</p>
      <p className="dim">
        {target === null
          ? "クリップにするには、オーディオトラックの空のスロットを選んでから、ここを開いてください"
          : `入れる先: ${target.name}`}
      </p>
      <ul {...more} className="recovery-list" aria-label="テイク">
        {rows.map((row) => (
          <Take
            key={row.take}
            row={row}
            recover={
              target &&
              (() => {
                takes.perform(view, { op: "take_recover", take: row.take, at: target.at });
              })
            }
            discard={discard}
          />
        ))}
        {unreadable.map(({ take, problem }) => (
          <li key={take}>
            <div className="recovery-entry">
              <strong className="fit" title={take}>
                {take}
              </strong>
              <span className="error">{problem}</span>
            </div>
            <Discard
              name={take}
              free
              ask={() => {
                discard(take);
              }}
            />
          </li>
        ))}
      </ul>
    </>
  );
}

interface TakeProps {
  row: TakeRow;
  /** 選んである空のスロットに入れる。入れる先が無ければ null。 */
  recover: (() => void) | null;
  discard: (take: string) => void;
}

function Take({ row: { take, name, detail, notes, free }, recover, discard }: TakeProps) {
  return (
    <li>
      <div className="recovery-entry">
        <strong className="fit" title={`${name} (${take})`}>
          {name}
        </strong>
        <span>{detail}</span>
        {notes.length > 0 && <span className="error">{notes.join(" · ")}</span>}
      </div>
      <OpButton
        operation="take_recover"
        aria-label={`${name} (${detail}) をスロットに入れる`}
        title={recover === null ? "入れる先の、空のスロットが選ばれていません" : "選んである空のスロットに入れる"}
        disabled={recover === null || !free}
        onClick={() => recover?.()}
      >
        入れる
      </OpButton>
      <Discard
        name={`${name} (${detail})`}
        free={free}
        ask={() => {
          discard(take);
        }}
      />
    </li>
  );
}

function Discard({ name, free, ask }: { name: string; free: boolean; ask: () => void }) {
  return (
    <OpButton operation="take_discard" aria-label={`${name} を捨てる`} disabled={!free} onClick={ask}>
      捨てる…
    </OpButton>
  );
}
