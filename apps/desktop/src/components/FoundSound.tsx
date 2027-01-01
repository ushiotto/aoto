import type { Found } from "../hooks/useFound";
import type { MeterFeed } from "../hooks/useMeters";
import { unusable } from "../logic/foundImport";
import type { Choice } from "../logic/soundChoice";
import { paceText } from "../logic/foundTempo";
import { soundRow } from "../logic/sounds";
import { CutText } from "./CutText";
import { FoundPlay, FoundPeak, FoundSettings } from "./FoundPlay";
import { FoundWave } from "./FoundWave";
import { ImportButtons } from "./ImportButtons";

/** 一覧で選んだ音 1 つ: 名前とテンポとピーク、鳴らすボタンと波形、取り込むボタン。使えなくなったら、そのわけだけを出す。 */
export function FoundSound({ choice, found, meters }: { choice: Choice; found: Found; meters: MeterFeed }) {
  const { name, title } = soundRow(choice.sound);
  const why = unusable(choice);
  const { hear } = found;
  const tempo = paceText(found.tempo, hear.preview, choice.sound.path);
  return (
    <section className="found-sound" aria-label="選んだ音" title={title}>
      <div className="found-head">
        <CutText className="found-name" text={name} tail={14} />
        {why === null && (
          <span className="dim fit found-tempo" title={tempo.title}>
            {tempo.text}
          </span>
        )}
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
