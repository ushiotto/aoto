import type { ReactNode } from "react";
import type { ChainDragging } from "../hooks/useChainDrag";
import { useKeyNames } from "../hooks/useKeys";
import type { Removal } from "../hooks/useRemoval";
import type { Action } from "../logic/action";
import { isSource, KIND_NAMES, toggleBypass } from "../logic/devices";
import type { Device } from "../types";
import { HeadConfirm } from "./HeadConfirm";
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
  /** 開いているときに、プリセットの隣に出すもの。 */
  children?: ReactNode;
}

/** デバイスの見出し: 並べ替えのつまみ、開くボタン、バイパス、消すボタン (その場で確かめる)。音源は、開くだけ。 */
export function DeviceHead(props: Props) {
  const { device, prefix, number, open, withRack, dragging, run, onOpen, onPresets, removal, children } = props;
  const { shortcutOf } = useKeyNames();
  if (removal.asking === device.id) {
    return (
      <HeadConfirm
        operation="device_remove"
        text={`Remove ${number} ${KIND_NAMES[device.kind]}${withRack ? " + rack" : ""}?`}
        label={`${prefix} を消しますか`}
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
          title={`ドラッグで並べ替える (デバイスの中で ${shortcutOf("device_shift_up", "device_shift_down")} でも動く。ラックへの出し入れは ${shortcutOf("device_cross_up", "device_cross_down")})`}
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
      {open && children}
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
