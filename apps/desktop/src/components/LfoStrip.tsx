import { useState } from "react";
import { useHeir } from "../hooks/useHeir";
import { useLanding } from "../hooks/useLanding";
import { useLfoMap } from "../hooks/useLfoMap";
import type { Action } from "../logic/action";
import {
  ADD_PART,
  addLfo,
  addLfoRefusal,
  lfosOf,
  mapParts,
  ownerOf,
  PART_ATTRIBUTE,
  partMark,
  partName,
  partsOf,
} from "../logic/lfo";
import type { LineHost } from "../logic/lineHost";
import type { LfoId, View } from "../types";
import { LfoRow } from "./LfoRow";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  track: LineHost;
  run: (action: Action) => void;
}

/** いま出ている部品の名前 (フォーカスを継ぐ先)。 */
function partsShown(track: LineHost, mapping: LfoId | null, folded: boolean): readonly string[] {
  if (mapping !== null) return mapParts(mapping);
  return folded ? [] : partsOf(track);
}

/**
 * トラックかマスターの LFO の段。デバイスではないので、チェーンの並びの外、その下に置く。先をつまみで選んでいるあいだは、押すつまみに場所を譲って、
 * 頭の 1 行 (することと、終えるボタン) だけにする。
 */
export function LfoStrip({ view, track, run }: Props) {
  const lfos = lfosOf(track);
  const [folded, setFolded] = useState(false);
  const landing = useLanding<HTMLUListElement, string>((list, part) =>
    list.querySelector<HTMLElement>(`[${PART_ATTRIBUTE}="${part ?? ""}"] [role="slider"]`),
  );
  const reveal = (lfo: LfoId, key: string) => {
    landing.land(partName(lfo, key));
  };
  const map = useLfoMap(view, track, run, reveal);
  const heir = useHeir<HTMLDivElement>(partsShown(track, map.mapping, folded));
  const full = addLfoRefusal(track);
  // `key`: 終えるボタンが、同じ場所のたたむボタンに化けて、続けて押した Enter で段をたたまないように、作り直す。
  if (map.mapping !== null)
    return (
      <div key="mapping" {...heir} className="lfos">
        <div className="lfo-head" {...partMark(partName(map.mapping, ""))}>
          <OpButton operation="lfo_map_end" className="on" title="つまみを選ぶのを終える (Esc)" onClick={map.stop}>
            終える
          </OpButton>
          <output className="lfo-note">
            {map.ended}LFO {lfos.findIndex(({ id }) => id === map.mapping) + 1}: 印の付いたつまみを押すと、先になる
          </output>
        </div>
      </div>
    );
  return (
    <div key="strip" {...heir} className="lfos">
      <div className="lfo-head">
        <OpButton
          operation="lfo_fold"
          aria-expanded={!folded}
          title={folded ? "LFO の段を開く" : "LFO の段をたたむ"}
          onClick={() => {
            setFolded(!folded);
          }}
        >
          {folded ? "▸" : "▾"} LFO {lfos.length}
        </OpButton>
        <span {...partMark(ADD_PART)}>
          <OpButton
            operation="lfo_add"
            disabled={full !== null}
            title={full ?? "1 小節のサインを足す"}
            onClick={() => {
              setFolded(false);
              run(addLfo(track.id));
            }}
          >
            ＋ LFO
          </OpButton>
        </span>
        {full !== null && <span className="dim">{ownerOf(track)} 8 個まで</span>}
      </div>
      {!folded && lfos.length > 0 && (
        <ul ref={landing.root} className="lfo-list" aria-label={`${track.name} の LFO の一覧`}>
          {lfos.map((lfo, index) => (
            <LfoRow
              key={lfo.id}
              project={view.project}
              track={track}
              lfo={lfo}
              number={index + 1}
              map={map}
              run={run}
              reveal={reveal}
            />
          ))}
        </ul>
      )}
    </div>
  );
}
