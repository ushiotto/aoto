import { useDriven } from "../hooks/useDriven";
import { useMoved } from "../hooks/useMoving";
import { storedNote } from "../logic/driven";
import { mappable, type ScreenTarget } from "../logic/mapTargets";

interface Props<T extends string> {
  label: string;
  value: T;
  options: readonly T[];
  /** 選択肢の、画面での名前。なければ、値をそのまま出す。 */
  labels?: Readonly<Partial<Record<T, string>>>;
  /** 割り当ての先としての名前。割り当てられない項目なら、書かない。 */
  map?: ScreenTarget;
  onChange: (value: T) => void;
}

/** 種類を選ぶ項目。線が動かしていれば、いま鳴っている種類を見せる。選ぶと、手の値になる。 */
export function Choice<T extends string>({ label, value, options, labels, map, onChange }: Props<T>) {
  const driven = useDriven(map);
  const moved = useMoved(map);
  const heard = driven.overridden ? undefined : options.find((option) => option === moved);
  const nameOf = (option: T) => labels?.[option] ?? option;
  const notes = [driven.note, heard === undefined ? undefined : storedNote(nameOf(value))];
  return (
    <select
      className={driven.classOf()}
      title={notes.filter((text) => text !== undefined).join("。") || undefined}
      aria-label={label}
      {...mappable(map)}
      value={heard ?? value}
      onChange={(e) => {
        const chosen = options.find((o) => o === e.target.value);
        if (chosen !== undefined) onChange(chosen);
      }}
    >
      {options.map((o) => (
        <option key={o} value={o}>
          {nameOf(o)}
        </option>
      ))}
    </select>
  );
}
