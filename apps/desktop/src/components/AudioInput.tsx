import { useKeyNames } from "../hooks/useKeys";
import type { Ends } from "../logic/action";
import type { AudioChoice, AudioSeen } from "../logic/audio";
import {
  chosenInputValues,
  inputChannelOptions,
  inputChannelsChange,
  inputDeviceChange,
  inputOptions,
  offsetChange,
  offsetOn,
  parseOffset,
} from "../logic/audioInput";
import { OpButton } from "./OpButton";
import { Pick } from "./Pick";
import { ValueInput } from "./TextFields";

interface Props {
  audio: AudioSeen;
  /** 音声の設定を変える。CLI の `aoto --live audio-set …` と同じ操作。 */
  setAudio: (choice: AudioChoice, ends?: Ends) => void;
  /** 録ったテイクの一覧を開く。 */
  showTakes: () => void;
}

/** 録音に使う入力の設定: デバイス、チャンネル、ずらし。選んでも入力は開かない (開くのは、録音しているか、聞いているあいだだけ)。 */
export function AudioInput({ audio, setAudio, showTakes }: Props) {
  const { tooltipOf } = useKeyNames();
  const chosen = chosenInputValues(audio);
  return (
    <>
      <Pick
        label="入力デバイス"
        value={chosen.device}
        options={inputOptions(audio)}
        onPick={(id) => {
          setAudio((seen) => inputDeviceChange(seen, id));
        }}
      />
      <Pick
        label="入力チャンネル"
        value={chosen.channels}
        options={inputChannelOptions(audio)}
        onPick={(channels) => {
          setAudio((seen) => inputChannelsChange(seen, channels));
        }}
      />
      <div className="prefs-value" title="録った音が遅れて入るときに、前へ出すフレーム数 (後ろへは、負の数)">
        <span className="dim">ずらし</span>
        <ValueInput
          label="録音のずらし (フレーム)"
          value={chosen.offset}
          on={offsetOn(audio)}
          read={(typed) => {
            const frames = parseOffset(typed);
            if (frames === null) return null;
            return (ends) => {
              setAudio((seen) => offsetChange(seen, frames), ends);
            };
          }}
        />
      </div>
      <span className="spacer" />
      <OpButton operation="takes_open" title={tooltipOf("takes_open")} onClick={showTakes}>
        テイク…
      </OpButton>
    </>
  );
}
