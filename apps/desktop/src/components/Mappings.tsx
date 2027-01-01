import { useMapping } from "../hooks/useMapping";
import { useMidiStatus, type Midi } from "../hooks/useMidi";
import type { Action } from "../logic/action";
import { learningLabel, learningNote, mappingRows, removeMapping, WAY_NOTE, type MappingRow } from "../logic/mapping";
import { unseenTargets } from "../logic/mapTargets";
import { midiNotice } from "../logic/midi";
import type { View } from "../types";
import { MappingRange } from "./MappingRange";
import { MappingWay } from "./MappingWay";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  midi: Midi;
  run: (action: Action) => void;
}

/**
 * MIDI の割り当て: 「割り当てる」を押し、画面の部品を選び、つまみかパッドを動かす。Escape で終える。その横に、いまの割り当ての
 * 一覧 (範囲と、消すボタン)。割り当てはプロジェクトに入り、Undo で戻せる。
 */
export function Mappings({ view, midi, run }: Props) {
  const { status, error } = useMidiStatus(midi);
  const { active, start, stop, pick, ended } = useMapping(view, midi);
  const learning = learningLabel(view.project, status);
  const about = learningNote(status);
  const rows = mappingRows(view.project, status);
  const notice = midiNotice(status, error);
  return (
    <section className="mappings" aria-label="MIDI の割り当て">
      <OpButton
        operation="mapping_learn"
        className={active ? "on" : undefined}
        aria-pressed={active}
        title={active ? "割り当てを終える (Esc)" : "画面の部品を選んで、つまみかパッドを動かす"}
        onClick={active ? stop : start}
      >
        割り当てる
      </OpButton>
      {active && (
        <select
          aria-label="画面に部品のない操作を選ぶ"
          value=""
          onChange={(e) => {
            pick(e.target.value);
          }}
        >
          <option value="">ほかの操作…</option>
          {unseenTargets(view.project).map(([name, label]) => (
            <option key={name} value={name}>
              {label}
            </option>
          ))}
        </select>
      )}
      {active && (
        <output className="mapping-hint">
          {ended}
          {learning === null
            ? "割り当てる部品を押してください"
            : `${learning}: つまみかパッドを動かしてください (Esc でやめる)`}
          {about !== null && ` ${about}`}
        </output>
      )}
      {notice !== null && <span className={notice.error ? "error" : "dim"}>{notice.text}</span>}
      {rows.length === 0 && !active && <span className="dim">割り当てはまだありません</span>}
      {rows.some(({ way }) => way !== null) && <span className="mapping-note dim">{WAY_NOTE}</span>}
      {rows.length > 0 && (
        <ul className="mapping-list" aria-label="割り当ての一覧">
          {rows.map((row) => (
            <Row key={row.id} row={row} run={run} />
          ))}
        </ul>
      )}
    </section>
  );
}

/** 割り当て 1 つ。 */
function Row({ row, run }: { row: MappingRow; run: Props["run"] }) {
  const { id, source, target, note, way, range, shared, waiting } = row;
  const label = `${source} → ${target}`;
  return (
    <li className="mapping-row">
      <span className="fit" title={note === null ? label : `${label} — ${note}`}>
        {label}
      </span>
      {way && <MappingWay id={id} shown={way} label={label} run={run} />}
      {range && <MappingRange id={id} range={range} label={label} run={run} />}
      {shared.length > 0 && (
        <span className="mapping-mark" title={`同じつまみが、ほかも動かす: ${shared.join("、")}`}>
          共有 {shared.length}
        </span>
      )}
      {waiting && (
        <span className="mapping-mark" title="つまみの位置が、いまの値と離れている。通り過ぎると、動きはじめる">
          待ち
        </span>
      )}
      <OpButton
        operation="mapping_remove"
        aria-label={`${label} の割り当てを消す`}
        title="割り当てを消す (Undo で戻せる)"
        onClick={() => {
          run(removeMapping(id));
        }}
      >
        ×
      </OpButton>
    </li>
  );
}
