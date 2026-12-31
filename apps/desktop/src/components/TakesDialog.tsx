import type { ReactNode } from "react";
import { useBound } from "../hooks/useBound";
import { useMore } from "../hooks/useMore";
import type { TakeActions } from "../hooks/useTakes";
import { chosenSlot, type Chosen } from "../logic/slots";
import {
  DISCARD_OPERATIONS,
  discardDialog,
  discarding,
  landing,
  lapsOf,
  stillAsked,
  takeRows,
  type Discarding,
} from "../logic/takes";
import type { TakeList, View } from "../types";
import { Ask } from "./Ask";
import { Dialog, type DialogChoice } from "./Dialog";
import { DiscardTake, TakeEntry } from "./TakeEntry";

const BUTTONS: readonly DialogChoice<"close">[] = [
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: true },
];

interface Props {
  view: View;
  /** 選んであるスロット。空なら、テイクをそこに入れられる。 */
  selected: Chosen | null;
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
  const target = landing(view, chosenSlot(selected));
  const count = rows.length + unreadable.length;
  const [opened, openLaps] = useBound<string>((take) => (lapsOf(rows, take).length > 0 ? take : null));
  const more = useMore<HTMLUListElement>(count + lapsOf(rows, opened).length);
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
          <TakeEntry
            key={row.take}
            row={row}
            recover={
              target &&
              ((lap) => {
                takes.perform(view, { op: "take_recover", take: row.take, at: target.at, lap });
              })
            }
            discard={discard}
            open={row.take === opened}
            toggle={() => {
              openLaps(row.take === opened ? null : row.take);
            }}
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
            <DiscardTake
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
