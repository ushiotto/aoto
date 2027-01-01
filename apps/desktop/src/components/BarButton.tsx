import { useKeyNames } from "../hooks/useKeys";
import type { OperationId } from "../logic/keymap";
import { OpButton } from "./OpButton";

interface BarButtonProps {
  /** 操作の名前 (src/logic/keymap.ts の id)。ツールチップ (操作の名前とキー) は、そこから作る。 */
  id: OperationId;
  label: string;
  onPress: () => void;
}

/** 上の帯のボタン。 */
export function BarButton({ id, label, onPress }: BarButtonProps) {
  const { tooltipOf } = useKeyNames();
  return (
    <OpButton operation={id} title={tooltipOf(id)} onClick={onPress}>
      {label}
    </OpButton>
  );
}
