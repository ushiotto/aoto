interface Props<T extends string> {
  label: string;
  value: T;
  options: readonly T[];
  /** 選択肢の、画面での名前。なければ、値をそのまま出す。 */
  labels?: Readonly<Record<T, string>>;
  onChange: (value: T) => void;
}

/** 種類を選ぶ項目。 */
export function Choice<T extends string>({ label, value, options, labels, onChange }: Props<T>) {
  return (
    <select
      aria-label={label}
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
