import { useId } from "react";
import type { Option } from "../logic/audio";

interface Props {
  label: string;
  value: string;
  options: readonly Option[];
  onPick: (value: string) => void;
  /** 選べない理由。あれば、欄を無効にして、横に出す。 */
  locked?: string | null;
}

/** 音声の設定を 1 つ選ぶ項目。 */
export function Pick({ label, value, options, onPick, locked = null }: Props) {
  const reason = useId();
  return (
    <label>
      <span className="dim">{label}</span>
      <select
        aria-label={label}
        value={value}
        disabled={locked !== null}
        aria-describedby={locked === null ? undefined : reason}
        onChange={(e) => {
          onPick(e.target.value);
        }}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
      {locked !== null && (
        <span id={reason} className="dim">
          {locked}
        </span>
      )}
    </label>
  );
}
