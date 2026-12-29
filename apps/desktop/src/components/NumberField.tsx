import type { Submit } from "../hooks/useDrafts";
import type { View } from "../types";
import { ValueInput } from "./TextFields";

/** 打った値を選ぶ。画面だけのことなので、すぐに通る。 */
export const settling =
  (view: View, change: () => void): Submit =>
  (ends) => {
    change();
    ends.passed?.(view);
  };

/** 正の数の欄。 */
export function NumberField(props: {
  label: string;
  unit: string;
  value: number;
  view: View;
  parse: (typed: string) => number | null;
  onChange: (value: number) => void;
}) {
  const { label, unit, value, view, parse, onChange } = props;
  return (
    <>
      <ValueInput
        label={label}
        value={String(value)}
        on={String(value)}
        read={(typed) => {
          const read = parse(typed);
          return read === null
            ? null
            : settling(view, () => {
                onChange(read);
              });
        }}
      />
      <span className="dim">{unit}</span>
    </>
  );
}
