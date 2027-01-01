import type { ChainDragging } from "../hooks/useChainDrag";
import type { RackWork } from "../hooks/useRackWork";
import type { ChainHost } from "../logic/host";
import { addMacroRefusal } from "../logic/macros";
import { keyRack } from "../logic/keyFocus";
import { addRefusal, rackAsk, ungroupRefusal } from "../logic/rackEdit";
import type { RackLine } from "../logic/racks";
import { HeadConfirm } from "./HeadConfirm";
import { OpButton } from "./OpButton";
import { WhyButton } from "./WhyButton";

interface Props {
  host: ChainHost;
  line: RackLine;
  work: RackWork;
  dragging: ChainDragging;
  /** ドラッグしているデバイスを、入れられない・外へ出せないわけ。なければ null。 */
  refusal: string | null;
  /** このラックのプリセットの欄を開く。 */
  onPresets: () => void;
}

/** ラックの見出し: 並べ替えのつまみ、番号、プリセット、マクロを足す、チェーンを足す、ほどく、バイパス、消す (その場で確かめる)。ドラッグのあいだは、入れられないわけ。 */
export function RackHead({ host, line, work, dragging, refusal, onPresets }: Props) {
  const { rack, number } = line;
  const { bypassed = false } = rack;
  if (work.askingRack)
    return (
      <HeadConfirm
        operation="rack_remove"
        {...rackAsk(host, number, rack)}
        onConfirm={work.confirmRack}
        onCancel={work.dismiss}
      />
    );
  if (refusal !== null)
    return (
      <div className="rack-head refusing">
        <strong>Rack {number}</strong>
        <output>{refusal}</output>
      </div>
    );
  const name = `${host.name} ラック ${number}`;
  return (
    <div className="rack-head" {...keyRack(rack.id)}>
      <OpButton
        operation="rack_move"
        className="rack-grip"
        aria-label={`${name} を並べ替える`}
        title="ドラッグで、中のデバイスごと並べ替える (見出しの中で ⌘↑ / ⌘↓ でも動く)"
        onPointerDown={(e) => {
          dragging.begin(e, rack);
        }}
        {...dragging.handlers}
      >
        ≡
      </OpButton>
      <strong className="rack-title">Rack {number}</strong>
      <OpButton
        operation="presets_open"
        className="rack-presets"
        aria-label={`${name} のプリセット`}
        title="このラックのプリセットを、試す・保存する"
        onClick={onPresets}
      >
        Pre
      </OpButton>
      <WhyButton
        operation="macro_add"
        className="macro-add"
        aria-label={`${name} にマクロを足す`}
        title="マクロを足す。中のパラメータをいくつも、1 つのつまみで回す"
        why={addMacroRefusal(rack)}
        onClick={work.macros.add}
      >
        + macro
      </WhyButton>
      <WhyButton
        operation="rack_chain_add"
        aria-label={`${name} にチェーンを足す`}
        title="チェーンを足す。ミュートして足すので、音は変わらない"
        why={addRefusal(rack)}
        onClick={work.add}
      >
        + chain
      </WhyButton>
      <WhyButton
        operation="rack_ungroup"
        aria-label={`${name} をほどく`}
        title="ほどく。デバイスは同じ場所に残り、音は変わらない"
        why={ungroupRefusal(host, rack)}
        onClick={work.ungroup}
      >
        Ungroup
      </WhyButton>
      <OpButton
        operation="rack_bypass"
        className="rack-bypass"
        aria-label={`${name} をバイパスする`}
        aria-pressed={bypassed}
        title={bypassed ? "バイパスをやめる" : "ラックまるごとをバイパスする (音は素通り。中の設定は、そのまま残る)"}
        onClick={work.bypass}
      >
        Byp
      </OpButton>
      <OpButton
        operation="rack_remove"
        className="rack-remove"
        aria-label={`${name} を消す`}
        title="ラックを、中のデバイスごと消す"
        onClick={work.askRack}
      >
        ×
      </OpButton>
    </div>
  );
}
