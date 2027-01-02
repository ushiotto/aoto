import type { ChainDragging } from "../hooks/useChainDrag";
import { useKeyNames } from "../hooks/useKeys";
import type { Rack } from "../types";
import { OpButton } from "./OpButton";

export interface GripProps {
  /** 読み上げの名前 (どのトラックの、どのラックか)。 */
  name: string;
  rack: Rack;
  dragging: ChainDragging;
}

/** ラックを、中のデバイスごと並べ替えるつまみ。 */
export function RackGrip({ name, rack, dragging }: GripProps) {
  const { shortcutOf } = useKeyNames();
  return (
    <OpButton
      operation="rack_move"
      className="rack-grip"
      aria-label={`${name} を並べ替える`}
      title={`ドラッグで、中のデバイスごと並べ替える (見出しの中で ${shortcutOf("device_shift_up", "device_shift_down")} でも動く)`}
      onPointerDown={(e) => {
        dragging.begin(e, rack);
      }}
      {...dragging.handlers}
    >
      ≡
    </OpButton>
  );
}
