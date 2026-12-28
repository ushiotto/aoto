import { useId } from "react";
import type { FoundGrip } from "../hooks/useFoundDrag";
import type { FoundList } from "../hooks/useFoundList";
import { useNeeded } from "../hooks/useNeeded";
import { useEvenWindow } from "../hooks/useRowWindow";
import { ROW_HEIGHT, soundRow } from "../logic/sounds";
import type { SoundEntry } from "../types";
import { CutText } from "./CutText";
import { OpButton } from "./OpButton";

interface RowsProps {
  sounds: readonly SoundEntry[];
  matched: number;
  need: (rows: number) => void;
  found: FoundList;
  grip: FoundGrip;
}

/**
 * 音の一覧。100,000 個あっても、見えているところの行だけを描く。まだ読んでいない行は、場所だけを取る。
 * フォーカスは一覧が持ち、選んだ行は `aria-activedescendant` で言う。
 */
export function SoundRows({ sounds, matched, need, found: { choice, pick, land, rows: keys }, grip }: RowsProps) {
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
            grip={grip}
            press={(detail) => {
              // ドラッグを離したときのクリックでは、選ばない。
              if (grip.wasDragged(detail)) land();
              else pick(at);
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
  grip: FoundGrip;
  /** 押した。`detail` は、続けて何度めのクリックか (キーなら 0)。 */
  press: (detail: number) => void;
}

function Row({ id, sound, place, of, chosen, grip, press }: RowProps) {
  const row = soundRow(sound);
  return (
    <OpButton
      operation="sound_choose"
      id={id}
      className={`sound-row${row.dim ? " dim" : ""}${grip.carried === sound.path ? " carrying" : ""}`}
      title={row.title}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <option> は <select> の中だけのもの
      role="option"
      aria-selected={chosen}
      aria-posinset={place}
      aria-setsize={of}
      tabIndex={-1}
      {...grip.handlers}
      onPointerDown={(e) => {
        grip.begin(e, sound);
      }}
      onClick={({ detail }) => {
        press(detail);
      }}
    >
      <span className="sound-name">
        <CutText text={row.name} tail={14} />
        <CutText className="dim" text={row.place} tail={14} />
      </span>
      <span className="sound-detail">{row.detail}</span>
    </OpButton>
  );
}
