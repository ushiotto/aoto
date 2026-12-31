import { parseCount, FADES, fadeLabel, WAYS, type CutChoices } from "../logic/tableCut";
import { noteName } from "../logic/rollMath";
import { placed, type CutRange } from "../logic/tableRange";
import type { View } from "../types";
import { Choice } from "./Choice";
import { NumberField } from "./NumberField";

interface Props {
  view: View;
  choices: CutChoices;
  /** 範囲。音の長さがまだ分からなければ null。 */
  range: CutRange | null;
  choose: (change: Partial<CutChoices>) => void;
  prefix: string;
}

/** 切り方: 1 周期の決め方と、その値、波形の数、つなぎ目、範囲。 */
export function CutFields({ view, choices, range, choose, prefix }: Props) {
  const { way, frames, note, waves, fade } = choices;
  return (
    <div className="cut-fields">
      <Choice
        label={`${prefix} の 1 周期の決め方`}
        value={way}
        options={["pitch", "frames", "note"]}
        labels={WAYS}
        onChange={(chosen) => {
          choose({ way: chosen });
        }}
      />
      {way === "frames" && (
        <NumberField
          label={`${prefix} の 1 周期のフレーム数`}
          unit="フレーム"
          value={frames}
          view={view}
          parse={parseCount}
          onChange={(typed) => {
            choose({ frames: typed });
          }}
        />
      )}
      {way === "note" && (
        <NumberField
          label={`${prefix} の 1 周期のノート番号 (0〜127)`}
          unit={noteName(note)}
          value={note}
          view={view}
          parse={parseCount}
          onChange={(typed) => {
            choose({ note: typed });
          }}
        />
      )}
      <NumberField
        label={`${prefix} の波形の数`}
        unit="波形"
        value={waves}
        view={view}
        parse={parseCount}
        onChange={(typed) => {
          choose({ waves: typed });
        }}
      />
      <Choice
        label={`${prefix} のつなぎ目を混ぜる長さ`}
        value={String(fade)}
        options={FADES.map(String)}
        labels={Object.fromEntries(FADES.map((share) => [String(share), fadeLabel(share)]))}
        onChange={(chosen) => {
          choose({ fade: Number(chosen) });
        }}
      />
      {range !== null && (
        <span className="cut-range">
          <NumberField
            label={`${prefix} の切り始めのフレーム`}
            unit="–"
            value={range.start}
            view={view}
            parse={parseCount}
            onChange={(typed) => {
              choose(placed(range, "start", typed));
            }}
          />
          <NumberField
            label={`${prefix} の切り終わりのフレーム`}
            unit="フレーム"
            value={range.end}
            view={view}
            parse={parseCount}
            onChange={(typed) => {
              choose(placed(range, "end", typed));
            }}
          />
        </span>
      )}
    </div>
  );
}
