import { useNeeded } from "../hooks/useNeeded";
import { useEvenWindow } from "../hooks/useRowWindow";
import type { SoundActions } from "../hooks/useSounds";
import { matchedText, ROW_HEIGHT, soundRow } from "../logic/sounds";
import type { SoundEntry } from "../types";
import { CutText } from "./CutText";
import { OpButton } from "./OpButton";

/** 見つけた音と、その数。探せなければ、空とは言わずに、その理由と、することを出す。 */
export function SoundResults({ sounds }: { sounds: SoundActions }) {
  const { list, again, need } = sounds;
  const { report, unread, waiting, words, matched } = list;
  const ready = report?.index.state === "ready" && report.folders.length > 0;
  return (
    <>
      {waiting && <p className="dim">別の仕事が終わるのを待っています…</p>}
      {unread !== null && (
        <div className="sound-unread">
          <p className="error" role="alert">
            {unread}
          </p>
          <OpButton operation="sound_retry" title="はじめから探し直す" onClick={again}>
            もう 1 度探す
          </OpButton>
        </div>
      )}
      {report === null && unread === null && !waiting && <p className="dim">読んでいます…</p>}
      {ready && <output className="dim">{matchedText(words, matched)}</output>}
      {/* 別の言葉の一覧は、いちばん上から見せる。 */}
      {ready && matched > 0 && <Rows key={words} sounds={list.sounds} matched={matched} need={need} />}
    </>
  );
}

interface RowsProps {
  sounds: readonly SoundEntry[];
  matched: number;
  need: (rows: number) => void;
}

/** 音の一覧。100,000 個あっても、見えているところの行だけを描く。まだ読んでいない行は、場所だけを取る。 */
function Rows({ sounds, matched, need }: RowsProps) {
  const { box, rows } = useEvenWindow<HTMLElement>(matched, ROW_HEIGHT);
  useNeeded(rows.to, need);
  const read = sounds.slice(rows.from, rows.to);
  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- 長い一覧は、ここがスクロールする。Tab でここへ来て、矢印で送れるようにする
    <section {...box} className="sound-list" aria-label="見つけた音" tabIndex={0}>
      <ul>
        <li aria-hidden="true" style={{ height: rows.before }} />
        {read.map((sound, at) => (
          <Row key={sound.path} sound={sound} place={rows.from + at + 1} of={matched} />
        ))}
        {Array.from({ length: rows.to - rows.from - read.length }, (_, at) => (
          <li key={rows.from + read.length + at} className="sound-row dim" aria-busy="true">
            読んでいます…
          </li>
        ))}
        <li aria-hidden="true" style={{ height: rows.after }} />
      </ul>
    </section>
  );
}

function Row({ sound, place, of }: { sound: SoundEntry; place: number; of: number }) {
  const row = soundRow(sound);
  return (
    <li className={`sound-row${row.dim ? " dim" : ""}`} title={row.title} aria-posinset={place} aria-setsize={of}>
      <span className="sound-name">
        <CutText text={row.name} tail={14} />
        <CutText className="dim" text={row.place} tail={14} />
      </span>
      <span className="sound-detail">{row.detail}</span>
    </li>
  );
}
