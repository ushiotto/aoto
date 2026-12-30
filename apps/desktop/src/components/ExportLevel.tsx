import { AIMS, aimed, aimsNote, parseTarget } from "../logic/exportLevel";
import type { ExportChoices } from "../logic/exportOrder";
import type { View } from "../types";
import { NumberField } from "./NumberField";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  choices: ExportChoices;
  choose: (change: Partial<ExportChoices>) => void;
}

/** 大きさを、何にそろえるか。いくつでも選べる。 */
export function ExportLevel({ view, choices: { aims }, choose }: Props) {
  const note = aimsNote(aims);
  return (
    <div className="export-row">
      <span className="dim">そろえる</span>
      {AIMS.map(({ aim, operation, field, choice, unit }) => (
        <span className="export-aim" key={aim}>
          <OpButton
            operation={operation}
            className={aims[aim].on ? "on" : undefined}
            aria-pressed={aims[aim].on}
            onClick={() => {
              choose({ aims: aimed(aims, aim, { on: !aims[aim].on }) });
            }}
          >
            {choice}
          </OpButton>
          {aims[aim].on && (
            <NumberField
              label={field}
              unit={unit}
              value={aims[aim].at}
              view={view}
              parse={parseTarget}
              onChange={(at) => {
                choose({ aims: aimed(aims, aim, { at }) });
              }}
            />
          )}
        </span>
      ))}
      {note !== null && <span className="dim export-note">{note}</span>}
    </div>
  );
}
