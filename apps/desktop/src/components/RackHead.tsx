import type { RackWork } from "../hooks/useRackWork";
import type { ChainHost } from "../logic/host";
import { addRefusal, rackAsk, ungroupRefusal } from "../logic/rackEdit";
import type { RackLine } from "../logic/racks";
import { HeadConfirm } from "./HeadConfirm";
import { OpButton } from "./OpButton";
import { WhyButton } from "./WhyButton";

interface Props {
  host: ChainHost;
  line: RackLine;
  work: RackWork;
  /** ドラッグしているデバイスを、入れられない・外へ出せないわけ。なければ null。 */
  refusal: string | null;
}

/** ラックの見出し: 番号、チェーンを足す、ほどく、消す (その場で確かめる)。ドラッグのあいだは、入れられないわけ。 */
export function RackHead({ host, line, work, refusal }: Props) {
  const { rack, number } = line;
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
    <div className="rack-head">
      <strong>Rack {number}</strong>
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
        why={ungroupRefusal(rack)}
        onClick={work.ungroup}
      >
        Ungroup
      </WhyButton>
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
