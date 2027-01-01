import { useKeyNames } from "../hooks/useKeys";
import { OpButton } from "./OpButton";

const FACES = [
  { face: "audio", mark: "Audio", operation: "audio_open", title: "音声の出力の設定を見せる" },
  {
    face: "input",
    mark: "Input",
    operation: "input_open",
    title: "録音に使う入力の設定を見せる (選んでも、入力は開かない)",
  },
  { face: "midi", mark: "MIDI", operation: "midi_open", title: "MIDI の入力の設定と、届いているものを見せる" },
  { face: "map", mark: "Map", operation: "mapping_open", title: "MIDI のつまみとパッドの割り当てを見せる" },
  { face: "library", mark: "Lib", operation: "library_open", title: "プリセットを置くライブラリのフォルダを見せる" },
] as const;

/** 音声の設定の欄に、1 度に 1 つ見せる面。 */
export type PrefsFace = (typeof FACES)[number]["face"];

/** 見せる面を選ぶボタン。 */
export function PrefsFaces({ face, show }: { face: PrefsFace; show: (face: PrefsFace) => void }) {
  return (
    <div className="prefs-faces">
      {FACES.map(({ face: own, mark, operation, title }) => (
        <OpButton
          key={own}
          operation={operation}
          className={face === own ? "on" : undefined}
          aria-pressed={face === own}
          title={title}
          onClick={() => {
            show(own);
          }}
        >
          {mark}
        </OpButton>
      ))}
    </div>
  );
}

/** 欄を閉じるボタン。 */
export function PrefsClose({ close }: { close: () => void }) {
  const { shortcutOf } = useKeyNames();
  return (
    <OpButton
      operation="preferences"
      aria-label="音声の設定を閉じる"
      title={`閉じる (Esc / ${shortcutOf("preferences")})`}
      onClick={close}
    >
      ×
    </OpButton>
  );
}
