import {
  bufferChange,
  bufferOptions,
  chosenValues,
  deviceChange,
  deviceOptions,
  followChange,
  followsDefault,
  pairChange,
  pairLocked,
  pairOptions,
  rateChange,
  rateOptions,
  type AudioChoice,
  type AudioSeen,
} from "../logic/audio";
import { OpButton } from "./OpButton";
import { Pick } from "./Pick";

interface Props {
  audio: AudioSeen;
  /** 音声の設定を変える。CLI の `aoto --live audio-set …` と同じ操作。変えるものが無ければ (null)、何もしない。 */
  setAudio: (choice: AudioChoice) => void;
  /** 音声の流れを開き直す。CLI の `aoto --live audio-restart` と同じ操作。 */
  restartAudio: () => void;
}

/**
 * 出力の設定: デバイス、既定についていくか、サンプルレート、バッファ、出力チャンネルの組、開き直し。
 * どの操作も、依頼 1 つ (`aoto --live audio-set …` / `audio-restart`)。設定は、いつも 4 項目とも送る (src/logic/audio.ts)。
 */
export function AudioOutput({ audio, setAudio, restartAudio }: Props) {
  const { status } = audio;
  const chosen = chosenValues(audio);
  const follows = status !== null && followsDefault(status);
  return (
    <>
      <Pick
        label="出力デバイス"
        value={chosen.device}
        options={deviceOptions(audio)}
        onPick={(id) => {
          setAudio((seen) => deviceChange(seen, id));
        }}
      />
      <OpButton
        operation="audio_follow"
        className={follows ? "on" : undefined}
        aria-pressed={follows}
        title="システムの既定の出力が替わったら、そちらへ移る"
        onClick={() => {
          setAudio(followChange);
        }}
      >
        既定についていく
      </OpButton>
      <Pick
        label="サンプルレート"
        value={chosen.rate}
        options={rateOptions(audio)}
        onPick={(value) => {
          setAudio((seen) => rateChange(seen, value));
        }}
      />
      <Pick
        label="バッファ"
        value={chosen.buffer}
        options={bufferOptions(audio)}
        onPick={(value) => {
          setAudio((seen) => bufferChange(seen, value));
        }}
      />
      <Pick
        label="出力チャンネル"
        value={chosen.pair}
        options={pairOptions(audio)}
        locked={pairLocked(audio)}
        onPick={(value) => {
          setAudio((seen) => pairChange(seen, value));
        }}
      />
      <span className="spacer" />
      <OpButton operation="audio_restart" title="音声の流れを開き直す" onClick={restartAudio}>
        Restart
      </OpButton>
    </>
  );
}
