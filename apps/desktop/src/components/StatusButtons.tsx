import { useKeyNames } from "../hooks/useKeys";
import type { RefObject } from "react";
import type { AudioSeen } from "../logic/audio";
import { indicatorText, longSoundTexts, needsNotice, stateText } from "../logic/audioText";
import { OpButton } from "./OpButton";

interface Props {
  /** 音声の状態 (まだ読めていなければ、読めなかった理由)。 */
  audio: Pick<AudioSeen, "status" | "statusError">;
  /** 音声の設定の欄を開いているか。 */
  preferences: boolean;
  /** 音を探す欄を開いているか。 */
  browser: boolean;
  /** 音を探す欄を開くボタン。欄を閉じたら、ここへ戻る。 */
  browserOpener: RefObject<HTMLButtonElement | null>;
  showPreferences: (open: boolean) => void;
  showShortcuts: (open: boolean) => void;
  showBrowser: (open: boolean) => void;
  /** 音を書き出すダイアログを開く。 */
  showExport: () => void;
}

/** 下の帯の右の端: 音の書き出し、音を探す欄、ショートカットの一覧、音声の設定を開くボタン。 */
export function StatusButtons({
  audio,
  preferences,
  browser,
  browserOpener,
  showPreferences,
  showShortcuts,
  showBrowser,
  showExport,
}: Props) {
  const { tooltipOf } = useKeyNames();
  return (
    <>
      <OpButton
        operation="export_open"
        className="keys-button"
        aria-label="音を書き出す"
        title={tooltipOf("export_open")}
        onClick={showExport}
      >
        Export
      </OpButton>
      <OpButton
        ref={browserOpener}
        operation="sounds_open"
        className="keys-button"
        aria-label="音を探す"
        aria-expanded={browser}
        title={tooltipOf("sounds_open")}
        onClick={() => {
          showBrowser(!browser);
        }}
      >
        Sounds
      </OpButton>
      <OpButton
        operation="shortcuts"
        className="keys-button"
        aria-label="ショートカットの一覧"
        title={tooltipOf("shortcuts")}
        onClick={() => {
          showShortcuts(true);
        }}
      >
        Keys
      </OpButton>
      <OpButton
        operation="preferences"
        className={`audio-state ${needsNotice(audio.status) ? "silent" : ""}`}
        aria-label="音声の設定"
        aria-expanded={preferences}
        title={[stateText(audio.status, audio.statusError), ...longSoundTexts(audio.status)].join("\n")}
        onClick={() => {
          showPreferences(!preferences);
        }}
      >
        {indicatorText(audio.status)}
      </OpButton>
    </>
  );
}
