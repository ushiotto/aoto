import type { Action } from "../logic/action";
import { readKeys } from "../logic/padGrid";
import { renamePad, setPadKeys } from "../logic/pads";
import type { Pad, Track } from "../types";
import { ValueInput } from "./TextFields";

interface Props {
  track: Track;
  pad: Pad;
  /** 読み上げの名前の頭 (どのパッドか)。 */
  name: string;
  run: (action: Action) => void;
}

/** パッドの名前と、鳴らすノート、強さの範囲の欄。 */
export function PadKeys({ track, pad, name, run }: Props) {
  const on = [pad.id, pad.note, pad.low, pad.high].join();
  const keys = (part: "note" | "low" | "high") => (typed: string) => {
    const next = readKeys(pad, part, typed);
    return (
      next &&
      ((ends: object) => {
        run({ alone: setPadKeys(track, pad, next), ...ends });
      })
    );
  };
  return (
    <div className="pad-keys">
      <ValueInput
        label={`${name} の名前`}
        value={pad.name}
        on={`${String(pad.id)} ${pad.name}`}
        read={(typed) => (ends) => {
          run({ alone: renamePad(track, pad, typed), ...ends });
        }}
      />
      <span className="dim">ノート</span>
      <ValueInput label={`${name} のノート`} value={String(pad.note)} on={on} read={keys("note")} />
      <span className="dim">強さ</span>
      <ValueInput label={`${name} の強さの下限`} value={String(pad.low)} on={on} read={keys("low")} />
      <span className="dim">–</span>
      <ValueInput label={`${name} の強さの上限`} value={String(pad.high)} on={on} read={keys("high")} />
    </div>
  );
}
