import type { OperationId } from "../logic/keymap";
import type { Direction } from "../logic/trackCommands";
import { Choice } from "./Choice";
import { Stepper } from "./Stepper";

interface Props<D extends string, U extends string> {
  /** 読み上げる名前の頭 (「フォローアクション」)。 */
  label: string;
  /** 割合と間隔のボタンが名乗る操作。 */
  operations: { chance: OperationId; count: OperationId };
  /** いまの設定。まだ何も決めていなければ null。 */
  value: { a: D; b: D; chance: number; count: number; unit: U } | null;
  options: readonly D[];
  labels: Readonly<Record<D, string>>;
  units: readonly U[];
  unitLabels: Readonly<Record<U, string>>;
  /** A を選んだ。「なし」なら null。 */
  onAction: (choice: D | null) => void;
  onOther: (choice: D) => void;
  onChance: (direction: Direction) => void;
  onCount: (direction: Direction) => void;
  onUnit: (unit: U) => void;
}

const NONE = "none";

/** フォローアクションの中身: すること A、その割合、すること B、間隔。クリップとシーンで同じ。 */
export function FollowFields<D extends string, U extends string>({
  label,
  operations,
  value,
  options,
  labels,
  units,
  unitLabels,
  onAction,
  onOther,
  onChance,
  onCount,
  onUnit,
}: Props<D, U>) {
  const first: Record<D | typeof NONE, string> = { ...labels, [NONE]: "なし" };
  return (
    <>
      <span className="dim">A</span>
      <Choice<D | typeof NONE>
        label={`${label} A`}
        value={value?.a ?? NONE}
        options={[NONE, ...options]}
        labels={first}
        onChange={(choice) => {
          onAction(options.find((own) => own === choice) ?? null);
        }}
      />
      {value && (
        <>
          <Stepper
            operation={operations.chance}
            name="割合"
            label={`${label} A の割合`}
            value={`${value.chance}%`}
            onStep={onChance}
          />
          <span className="dim">B</span>
          <Choice label={`${label} B`} value={value.b} options={options} labels={labels} onChange={onOther} />
          <Stepper
            operation={operations.count}
            name="間隔"
            label={`${label}の間隔`}
            value={String(value.count)}
            onStep={onCount}
          />
          <Choice
            label={`${label}の間隔の単位`}
            value={value.unit}
            options={units}
            labels={unitLabels}
            onChange={onUnit}
          />
        </>
      )}
    </>
  );
}
