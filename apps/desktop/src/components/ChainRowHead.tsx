import type { RackWork } from "../hooks/useRackWork";
import type { Action } from "../logic/action";
import type { ChainHost } from "../logic/host";
import { chainAsk, toggleChainMute } from "../logic/rackEdit";
import type { ChainRow } from "../logic/racks";
import type { Rack } from "../types";
import { HeadConfirm } from "./HeadConfirm";
import { OpButton } from "./OpButton";
import { EditInput } from "./TextFields";

interface Props {
  host: ChainHost;
  rack: Rack;
  row: ChainRow;
  open: boolean;
  onToggle: () => void;
  work: RackWork;
  run: (action: Action) => void;
}

/** チェーンの行: 開く・たたむボタン (番号・名前・音量・デバイスの数) と、離して置いたミュート。書き換えと確認は、行の場所に出る。 */
export function ChainRowHead({ host, rack, row, open, onToggle, work, run }: Props) {
  const { chain, number, name, gain, count, label, state } = row;
  if (work.askingChain === chain.id)
    return (
      <HeadConfirm
        operation="rack_chain_remove"
        {...chainAsk(label, number, chain)}
        onConfirm={() => {
          work.confirmChain(chain);
        }}
        onCancel={work.dismiss}
      />
    );
  return (
    <div className={`rack-row${chain.muted ? " muted" : ""}`}>
      {work.naming === chain.id ? (
        <EditInput
          className="chain-name-input"
          label={`${label} の新しい名前`}
          text={chain.name}
          onLeave={work.leave}
          onCancel={work.dismiss}
          onCommit={(typed) => {
            work.rename(chain, typed);
          }}
        />
      ) : (
        <OpButton
          operation="rack_chain_open"
          className="rack-chain"
          data-rack-chain={chain.id}
          aria-label={label}
          aria-expanded={open}
          title={`${state}。中のデバイスを${open ? "たたむ" : "見る"}`}
          onClick={onToggle}
        >
          <span>
            {open ? "▾" : "▸"} {number}
          </span>
          <span className="rack-name fit">{name}</span>
          <span className="rack-gain">{gain}</span>
          <span className="rack-count">{count}</span>
        </OpButton>
      )}
      <OpButton
        operation="rack_chain_mute"
        className="rack-mute"
        aria-label={`${label} をミュートする`}
        aria-pressed={chain.muted}
        title={chain.muted ? "ミュート中。押すと、鳴らす" : "このチェーンだけをミュートする"}
        onClick={() => {
          run(toggleChainMute(host, rack, chain));
        }}
      >
        M
      </OpButton>
    </div>
  );
}
