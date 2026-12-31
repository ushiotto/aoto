import { targetText, type Target } from "../logic/routeTargets";
import type { TrackId } from "../types";

interface Props {
  /** 一覧に足す欄か (決める欄ではなく)。 */
  add?: boolean;
  label: string;
  /** 選ばれている行き先。なければ、先頭の項目。 */
  value: TrackId | null;
  /** 先頭の項目 (行き先ではないもの) の文字。 */
  first: string;
  targets: readonly Target[];
  /** 選んだ行き先。先頭の項目なら null。 */
  onChoose: (target: TrackId | null) => void;
}

/** 行き先を選ぶ欄。選べない行き先も、アプリが断る理由と一緒に、選べない項目として並べる。 */
export function RouteSelect({ add = false, label, value, first, targets, onChoose }: Props) {
  return (
    <select
      className={`route-target${add ? " chain-add" : ""}`}
      aria-label={label}
      value={value ?? ""}
      onChange={(e) => {
        onChoose(targets.find(({ id }) => String(id) === e.target.value)?.id ?? null);
      }}
    >
      <option value="">{first}</option>
      {targets.map((target) => (
        <option key={target.id} value={target.id} disabled={target.refused !== null}>
          {targetText(target)}
        </option>
      ))}
    </select>
  );
}
