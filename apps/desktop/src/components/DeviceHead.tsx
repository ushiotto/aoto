import type { ChainDragging } from "../hooks/useChainDrag";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Removal } from "../hooks/useRemoval";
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
  /** 消すと、ラックごと消えるか (その最後の 1 つか)。 */
  withRack: boolean;
  dragging: ChainDragging;
  run: (action: Action) => void;
  onOpen: () => void;
  /** このデバイスのプリセットの欄を開く。 */
  onPresets: () => void;
  removal: Removal;
}

/** デバイスの見出し: 並べ替えのつまみ、開くボタン、バイパス、消すボタン (その場で確かめる)。音源は、開くだけ。 */
export function DeviceHead(props: Props) {
  const { device, prefix, number, open, withRack, dragging, run, onOpen, onPresets, removal } = props;
  if (removal.asking === device.id) {
    return (
      <RemoveConfirm
        prefix={prefix}
        name={`${number} ${KIND_NAMES[device.kind]}${withRack ? " + rack" : ""}`}
        onCancel={() => {
          removal.dismiss(device);
        }}
        onConfirm={() => {
          removal.confirm(device);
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
      {open && (
        <OpButton
          operation="presets_open"
          className="device-presets"
          aria-label={`${prefix} のプリセット`}
          title="このデバイスのプリセットを、試す・保存する"
          onClick={onPresets}
        >
          Pre
        </OpButton>
      )}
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
            removal.ask(device);
          }}
        >
          ×
        </OpButton>
      )}
    </div>
  );
}

/** 消す前の確認。見出しの場所にそのまま出て、どれを消すかを名前で言う。フォーカスは「No」に置く。「やめる」(Escape) を引き受ける。 */
function RemoveConfirm({
  prefix,
  name,
  onConfirm,
  onCancel,
}: {
  prefix: string;
  /** 見出しに出ている名前 (番号と種類)。 */
  name: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const no = useFocusOnMount<HTMLButtonElement>();
  const target = useKeyTarget({ cancel: onCancel });
  return (
    <div className="device-head confirm" role="alertdialog" aria-label={`${prefix} を消しますか`} {...target}>
      <span className="fit">Remove {name}?</span>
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
