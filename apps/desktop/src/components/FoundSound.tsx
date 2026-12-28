import type { Found } from "../hooks/useFound";
import type { MeterFeed } from "../hooks/useMeters";
import { unusable } from "../logic/foundImport";
import type { Choice } from "../logic/soundChoice";
import { soundRow } from "../logic/sounds";
import { CutText } from "./CutText";
import { FoundPlay, FoundPeak, FoundSettings } from "./FoundPlay";
import { FoundWave } from "./FoundWave";
import { ImportButtons } from "./ImportButtons";

/** 一覧で選んだ音 1 つ: 名前とピーク、鳴らすボタンと波形、取り込むボタン。使えなくなったら、そのわけだけを出す。 */
export function FoundSound({ choice, found, meters }: { choice: Choice; found: Found; meters: MeterFeed }) {
  const { name, title } = soundRow(choice.sound);
  const why = unusable(choice);
  const { hear } = found;
  return (
    <section className="found-sound" aria-label="選んだ音" title={title}>
      <div className="found-head">
        <CutText className="found-name" text={name} tail={14} />
        {why === null && hear.preview !== null && (
          <FoundPeak preview={hear.preview} path={choice.sound.path} meters={meters} />
        )}
      </div>
      {why === null ? (
        <>
          <div className="found-hear">
            <FoundPlay name={name} hear={hear} />
            <FoundWave name={name} wave={found.wave} again={found.again} />
          </div>
          <FoundSettings hear={hear} />
          <ImportButtons found={found} />
        </>
      ) : (
        <output className="error">{why}</output>
      )}
    </section>
  );
}
