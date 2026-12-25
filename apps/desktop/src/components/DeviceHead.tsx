import { useState } from "react";
import type { ChainDragging } from "../hooks/useChainDrag";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action } from "../logic/action";
import { isSource, KIND_NAMES, toggleBypass } from "../logic/devices";
import type { Device } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  device: Device;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  /** 表示する番号 (1 始まり)。 */
  number: number;
  open: boolean;
  dragging: ChainDragging;
  run: (action: Action) => void;
  onOpen: () => void;
  onRemove: () => void;
}

/** デバイスの見出し: 並べ替えのつまみ、開くボタン、バイパス、消すボタン (その場で確かめる)。音源は、開くだけ。 */
export function DeviceHead({ device, prefix, number, open, dragging, run, onOpen, onRemove }: Props) {
  const [confirming, setConfirming] = useState(false);
  const idle = () => {
    setConfirming(false);
  };
  if (confirming) {
    return (
      <RemoveConfirm
        prefix={prefix}
        onCancel={idle}
        onConfirm={() => {
          idle();
          onRemove();
        }}
      />
    );
  }
  const source = isSource(device);
  return (
    <div className="device-head">
      {!source && (
        <OpButton
          operation="device_move"
          className="device-grip"
          aria-label={`${prefix} を並べ替える`}
          title="ドラッグで並べ替える (デバイスの中で ⌘↑ / ⌘↓ でも動く)"
          onPointerDown={(e) => {
            dragging.begin(e, device);
          }}
          {...dragging.handlers}
        >
          ≡
        </OpButton>
      )}
      <OpButton
        operation="device_open"
        className="device-name fit"
        aria-label={prefix}
        aria-expanded={open}
        title={`${prefix} のつまみを開く`}
        onClick={onOpen}
      >
        {number} {KIND_NAMES[device.kind]}
      </OpButton>
      {!source && (
        <OpButton
          operation="device_bypass"
          className="device-bypass"
          aria-label={`${prefix} をバイパスする`}
          aria-pressed={device.bypassed}
          title={device.bypassed ? "バイパスをやめる" : "バイパスする (音は素通り)"}
          onClick={() => {
            run(toggleBypass(device.id));
          }}
        >
          Byp
        </OpButton>
      )}
      {!source && (
        <OpButton
          operation="device_remove"
          className="device-remove"
          aria-label={`${prefix} を消す`}
          title="デバイスを消す"
          onClick={() => {
            setConfirming(true);
          }}
        >
          ×
        </OpButton>
      )}
    </div>
  );
}

/** 消す前の確認。見出しの場所にそのまま出る。フォーカスは「No」に置く。「やめる」(Escape) を引き受ける。 */
function RemoveConfirm({
  prefix,
  onConfirm,
  onCancel,
}: {
  prefix: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const no = useFocusOnMount<HTMLButtonElement>();
  const target = useKeyTarget({ cancel: onCancel });
  return (
    <div className="device-head confirm" role="alertdialog" aria-label={`${prefix} を消しますか`} {...target}>
      <span>Remove?</span>
      <OpButton
        operation="device_remove"
        className="confirm-choice"
        title="このデバイスを消す (Undo で戻せる)"
        onClick={onConfirm}
      >
        Yes
      </OpButton>
      <OpButton operation="cancel" ref={no} className="confirm-choice" title="消さない (Esc)" onClick={onCancel}>
        No
      </OpButton>
    </div>
  );
}
