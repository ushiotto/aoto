import type { ReactNode } from "react";
import { useRackFold } from "../hooks/useRackFold";
import { dropIn, type ChainDrag } from "../logic/chainDrag";
import type { ChainHost } from "../logic/host";
import { chainRows, emptyText, type ChainRow, type RackLine } from "../logic/racks";
import type { DeviceId } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  host: ChainHost;
  line: RackLine;
  /** つまみの開いているデバイス。 */
  opened: DeviceId | undefined;
  drag: ChainDrag | null;
  /** デバイス 1 つの行。 */
  card: (device: DeviceId) => ReactNode;
}

/** ラック 1 つ: 囲みの中に、チェーンの行が縦に並び、開いている 1 本だけが、中のデバイスを見せる。 */
export function RackCard({ host, line, opened, drag, card }: Props) {
  const { rack, number, lead } = line;
  const { open, toggle } = useRackFold(rack, opened);
  const drop = dropIn(drag, lead);
  return (
    <li className={`rack${drop === "before" ? " drop-before" : ""}`} data-lead={lead}>
      <div className="rack-head">
        <strong>Rack {number}</strong>
        <span className="dim">チェーン {rack.chains.length} 本</span>
      </div>
      <ol className="rack-chains" aria-label={`${host.name} ラック ${number} のチェーン`}>
        {chainRows(host, number, rack).map(({ chain, ...row }) => (
          <li key={chain.id}>
            <ChainButton
              row={{ chain, ...row }}
              open={chain.id === open}
              onToggle={() => {
                toggle(chain.id);
              }}
            />
            {chain.id === open && chain.devices.length === 0 && <p className="device-note">{emptyText(chain)}</p>}
            {chain.id === open && chain.devices.length > 0 && (
              <ol className={`rack-devices${drop === chain.id ? " drop-last" : ""}`}>
                {chain.devices.map((device) => card(device))}
              </ol>
            )}
          </li>
        ))}
      </ol>
    </li>
  );
}

interface RowProps {
  row: ChainRow;
  open: boolean;
  onToggle: () => void;
}

/** チェーンの行: 番号・名前・ミュート・音量・デバイスの数。押すと、開く・たたむ。 */
function ChainButton({ row, open, onToggle }: RowProps) {
  const { chain, number, name, gain, count, label, state } = row;
  return (
    <OpButton
      operation="rack_chain_open"
      className={`rack-chain${chain.muted ? " muted" : ""}`}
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
      {chain.muted && <span className="rack-mute">Mute</span>}
      <span className="rack-gain">{gain}</span>
      <span className="rack-count">{count}</span>
    </OpButton>
  );
}
