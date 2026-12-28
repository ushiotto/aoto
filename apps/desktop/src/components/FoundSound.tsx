import type { Found } from "../hooks/useFound";
import { unusable } from "../logic/foundImport";
import type { Choice } from "../logic/soundChoice";
import { soundRow } from "../logic/sounds";
import { CutText } from "./CutText";
import { FoundWave } from "./FoundWave";
import { ImportButtons } from "./ImportButtons";

/** 一覧で選んだ音 1 つ: 名前、波形、取り込むボタン。使えなくなったら、そのわけだけを出す。 */
export function FoundSound({ choice, found }: { choice: Choice; found: Found }) {
  const { name, title } = soundRow(choice.sound);
  const why = unusable(choice);
  return (
    <section className="found-sound" aria-label="選んだ音" title={title}>
      <CutText className="found-name" text={name} tail={14} />
      {why === null ? (
        <>
          <FoundWave name={name} wave={found.wave} again={found.again} />
          <ImportButtons found={found} />
        </>
      ) : (
        <output className="error">{why}</output>
      )}
    </section>
  );
}
