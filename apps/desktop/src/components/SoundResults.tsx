import { useId } from "react";
import type { FoundList } from "../hooks/useFoundList";
import { useNeeded } from "../hooks/useNeeded";
import { useEvenWindow } from "../hooks/useRowWindow";
import type { SoundActions } from "../hooks/useSounds";
import { plain } from "../logic/plainText";
import { foundText, isListed, ROW_HEIGHT, soundRow } from "../logic/sounds";
import type { SoundEntry } from "../types";
import { CutText } from "./CutText";
import { OpButton } from "./OpButton";

interface Props {
  sounds: SoundActions;
  /** フォルダを調べているか。 */
  scanning: boolean;
  found: FoundList;
}

/** 見つけた音と、いまの状態 1 つ (見つけた数、読んでいること、探せない理由と、すること)。 */
export function SoundResults({ sounds, scanning, found }: Props) {
  const { list, again, need } = sounds;
  const { state, matched } = list;
  const text = foundText(list, scanning);
  return (
    <>
      {typeof state === "object" && (
        <div className="sound-unread">
          <p className="error" role="alert">
            {plain(state.why)}
          </p>
          <OpButton operation="sound_retry" title="はじめから探し直す" onClick={again}>
            もう 1 度探す
          </OpButton>
        </div>
      )}
      {text !== null && <output className="dim">{text}</output>}
      {isListed(list) && <SoundRows sounds={list.sounds} matched={matched} need={need} found={found} />}
    </>
  );
}

interface RowsProps {
  sounds: readonly SoundEntry[];
  matched: number;
  need: (rows: number) => void;
  found: FoundList;
}

/**
 * 音の一覧。100,000 個あっても、見えているところの行だけを描く。まだ読んでいない行は、場所だけを取る。
 * フォーカスは一覧が持ち、選んだ行は `aria-activedescendant` で言う。
 */
function SoundRows({ sounds, matched, need, found: { choice, pick, rows: keys } }: RowsProps) {
  const { box, rows } = useEvenWindow<HTMLDivElement>(matched, ROW_HEIGHT);
  const id = useId();
  useNeeded(rows.to, need);
  const read = sounds.slice(rows.from, rows.to);
  const chosen = choice?.state === "here" ? choice.at : null;
  const drawn = chosen !== null && chosen >= rows.from && chosen < rows.from + read.length;
  return (
    <div
      {...box}
      {...keys}
      className="sound-list"
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <select> では、行を見えるところだけ描くことも、2 段の行もできない
      role="listbox"
      aria-label="見つけた音"
      aria-activedescendant={drawn ? `${id}-${String(chosen)}` : undefined}
      tabIndex={0}
    >
      <div aria-hidden="true" style={{ height: rows.before }} />
      {read.map((sound, index) => {
        const at = rows.from + index;
        return (
          <Row
            key={sound.path}
            id={`${id}-${String(at)}`}
            sound={sound}
            place={at + 1}
            of={matched}
            chosen={at === chosen}
            pick={() => {
              pick(at);
            }}
          />
        );
      })}
      {Array.from({ length: rows.to - rows.from - read.length }, (_, at) => (
        <div key={rows.from + read.length + at} className="sound-row dim" aria-busy="true">
          読んでいます…
        </div>
      ))}
      <div aria-hidden="true" style={{ height: rows.after }} />
    </div>
  );
}

interface RowProps {
  id: string;
  sound: SoundEntry;
  place: number;
  of: number;
  chosen: boolean;
  pick: () => void;
}

function Row({ id, sound, place, of, chosen, pick }: RowProps) {
  const row = soundRow(sound);
  return (
    <OpButton
      operation="sound_choose"
      id={id}
      className={`sound-row${row.dim ? " dim" : ""}`}
      title={row.title}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <option> は <select> の中だけのもの
      role="option"
      aria-selected={chosen}
      aria-posinset={place}
      aria-setsize={of}
      tabIndex={-1}
      onClick={pick}
    >
      <span className="sound-name">
        <CutText text={row.name} tail={14} />
        <CutText className="dim" text={row.place} tail={14} />
      </span>
      <span className="sound-detail">{row.detail}</span>
    </OpButton>
  );
}
