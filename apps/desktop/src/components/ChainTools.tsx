import type { ReactNode } from "react";
import type { RackWork } from "../hooks/useRackWork";
import { useTurn, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { holdingChain } from "../logic/held";
import { keyOwner } from "../logic/keyFocus";
import type { ChainRow } from "../logic/racks";
import { OpButton } from "./OpButton";
import { ParamDial } from "./ParamDial";
import { WhyButton } from "./WhyButton";

interface Props {
  row: ChainRow;
  /** チェーンを複製できないわけ。できるなら null。 */
  whyOne: string | null;
  /** チェーンを消せないわけ。消せるなら null。 */
  whyKept: string | null;
  work: RackWork;
  run: (action: Action) => void;
  grasp: Grasp;
  /** エフェクトを足す欄。 */
  children: ReactNode;
}

/** 開いているチェーンの道具: 音量のつまみ、名前、複製、エフェクトを足す欄、消すボタン。 */
export function ChainTools({ row, whyOne, whyKept, work, run, grasp, children }: Props) {
  const { chain, label } = row;
  const held = holdingChain(chain.id);
  const turning = useTurn(held, grasp);
  return (
    <div className="chain-tools" {...keyOwner(held.owner)}>
      <ParamDial
        param="level_db"
        caption="Gain"
        value={chain.gain_db}
        turning={turning}
        label={`${label} の音量`}
        run={run}
      />
      <OpButton
        operation="rack_chain_rename"
        className="chain-name"
        aria-label={`${label} の名前を変える`}
        title="チェーンの名前を変える"
        onClick={() => {
          work.name(chain);
        }}
      >
        Name
      </OpButton>
      <WhyButton
        operation="rack_chain_duplicate"
        className="chain-duplicate"
        aria-label={`${label} を複製する`}
        title="チェーンを、中のデバイスとマクロの先ごと、すぐ下に複製する。ミュートして足すので、音は変わらない"
        why={whyOne}
        onClick={() => {
          work.duplicate(chain);
        }}
      >
        Dup
      </WhyButton>
      {children}
      <WhyButton
        operation="rack_chain_remove"
        className="chain-remove"
        aria-label={`${label} を消す`}
        title="チェーンを、中のデバイスごと消す"
        why={whyKept}
        onClick={() => {
          work.askChain(chain);
        }}
      >
        ×
      </WhyButton>
    </div>
  );
}
