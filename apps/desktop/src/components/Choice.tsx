import { useDriven } from "../hooks/useDriven";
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

/** 種類を選ぶ項目。 */
export function Choice<T extends string>({ label, value, options, labels, map, onChange }: Props<T>) {
  const driven = useDriven(map);
  return (
    <select
      className={driven.classOf()}
      title={driven.note}
      aria-label={label}
      {...mappable(map)}
      value={value}
      onChange={(e) => {
        const chosen = options.find((o) => o === e.target.value);
        if (chosen !== undefined) onChange(chosen);
      }}
    >
      {options.map((o) => (
        <option key={o} value={o}>
          {labels?.[o] ?? o}
        </option>
      ))}
    </select>
  );
}
