import type { Action } from "../logic/action";
import { setWay, type WayShown } from "../logic/mapControl";
import type { MappingId } from "../types";

interface Props {
  id: MappingId;
  shown: WayShown;
  /** 読み上げの名前の頭 (どのつまみの、どの先か)。 */
  label: string;
  run: (action: Action) => void;
}

/** つまみの送り方。届いた数からは分からないので、機器の設定に合わせて選ぶ。 */
export function MappingWay({ id, shown, label, run }: Props) {
  return (
    <select
      className="mapping-way"
      aria-label={`${label} の送り方`}
      title="機器の設定に合わせる。相対の 2 つの数は、1 つ進めたときと、1 つ戻したときに届くもの"
      value={shown.way}
      onChange={(e) => {
        run(setWay(id, e.target.value));
      }}
    >
      {shown.choices.map(([way, name]) => (
        <option key={way} value={way}>
          {name}
        </option>
      ))}
    </select>
  );
}
