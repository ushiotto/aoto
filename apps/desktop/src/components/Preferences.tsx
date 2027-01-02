import { useState, type ReactNode } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Midi } from "../hooks/useMidi";
import type { Ends } from "../logic/action";
import type { AudioChoice, AudioSeen } from "../logic/audio";
import { isSilent, lastEventText, listErrorText, longSoundTexts, stateText, warningTexts } from "../logic/audioText";
import { AudioInput } from "./AudioInput";
import { AudioOutput } from "./AudioOutput";
import { MidiInputs } from "./MidiInputs";
import { PrefsClose, PrefsFaces, type PrefsFace } from "./PrefsFaces";

interface Props {
  /** MIDI の割り当ての面 (文書の中のものなので、画面が渡す)。 */
  mappings: ReactNode;
  /** 利用者のライブラリの面 (文書への依頼として送るので、画面が渡す)。 */
  library: ReactNode;
  audio: AudioSeen;
  setAudio: (choice: AudioChoice, ends?: Ends) => void;
  restartAudio: () => void;
  /** 録ったテイクの一覧を開く。 */
  showTakes: () => void;
  midi: Midi;
  close: () => void;
}

/**
 * 音声の設定: 出力 ({@link AudioOutput}) と、録音の入力 ({@link AudioInput}) と、MIDI の入力 ({@link MidiInputs}) と MIDI の割り当て (src/components/Mappings.tsx) と、ライブラリのフォルダ (src/components/LibraryFolder.tsx) を、切り替えて見せる (並べると、最小の窓で
 * トラックの列が入りきらない)。その下に、音声のいまの状態。割り当てだけは、プロジェクトに入る。
 */
export function Preferences({ mappings, library, audio, setAudio, restartAudio, showTakes, midi, close }: Props) {
  const [face, setFace] = useState<PrefsFace>("audio");
  // 「やめる」(Escape) で、欄を閉じる。
  const target = useKeyTarget({ cancel: close });
  const { status } = audio;
  const last = lastEventText(status);
  const state = stateText(status, audio.statusError);
  const unlisted = listErrorText(audio);
  const long = longSoundTexts(status);
  return (
    <section className="prefs" aria-label="音声の設定" {...target}>
      <div className="prefs-row">
        <PrefsFaces face={face} show={setFace} />
        {face === "audio" && <AudioOutput audio={audio} setAudio={setAudio} restartAudio={restartAudio} />}
        {face === "input" && <AudioInput audio={audio} setAudio={setAudio} showTakes={showTakes} />}
        {face === "midi" && <MidiInputs midi={midi} />}
        {face === "map" && mappings}
        {face === "library" && library}
        <PrefsClose close={close} />
      </div>
      <output className="prefs-row prefs-state">
        <span className={`fit ${isSilent(status) ? "error" : ""}`} title={state}>
          {state}
        </span>
        <span className="dim">xruns {status?.xruns ?? 0}</span>
        {unlisted !== null && (
          <span className="error fit" title={unlisted}>
            {unlisted}
          </span>
        )}
        {warningTexts(status).map((warning) => (
          <span key={warning} className="error fit" title={warning}>
            {warning}
          </span>
        ))}
        {last !== null && (
          <span className="dim fit" title={`最後の出来事: ${last}`}>
            最後の出来事: {last}
          </span>
        )}
      </output>
      {long.length > 0 && (
        <output className="prefs-notices error" aria-label="長い音の知らせ">
          {long.map((notice) => (
            <span key={notice}>{notice}</span>
          ))}
        </output>
      )}
    </section>
  );
}
