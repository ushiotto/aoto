import type { FoundImport } from "../hooks/useFoundImport";
import { useFoundOutline } from "../hooks/useFoundOutline";
import type { SoundActions } from "../hooks/useSounds";
import { unusable, type FoundTarget } from "../logic/foundImport";
import type { Choice } from "../logic/soundChoice";
import { soundRow } from "../logic/sounds";
import type { SoundEntry } from "../types";
import { CutText } from "./CutText";
import { FoundWave } from "./FoundWave";
import { ImportButtons } from "./ImportButtons";

interface Props {
  choice: Choice;
  jobs: SoundActions["jobs"];
  targets: readonly FoundTarget[];
  importing: FoundImport;
  land: () => void;
}

/** 一覧で選んだ音 1 つ: 名前、波形、取り込むボタン。使えなくなったら、そのわけだけを出す。 */
export function FoundSound({ choice, jobs, targets, importing, land }: Props) {
  const { sound } = choice;
  const { name, title } = soundRow(sound);
  const why = unusable(choice);
  return (
    <section className="found-sound" aria-label="選んだ音" title={title}>
      <CutText className="found-name" text={name} tail={14} />
      {why === null ? (
        <Usable sound={sound} name={name} jobs={jobs} targets={targets} importing={importing} land={land} />
      ) : (
        <output className="error">{why}</output>
      )}
    </section>
  );
}

/** 使える音の、波形とボタン。波形を読もうとして、もう使えないと分かったら、ボタンは押せない。 */
function Usable({
  sound,
  name,
  jobs,
  ...rest
}: Omit<Props, "choice"> & {
  sound: SoundEntry;
  name: string;
}) {
  const { wave, again } = useFoundOutline(sound, jobs);
  const lost = wave.state === "failed" && wave.why.lost ? wave.why.text : null;
  return (
    <>
      <FoundWave name={name} wave={wave} again={again} />
      <ImportButtons sound={sound} lost={lost} {...rest} />
    </>
  );
}
