import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { MidiButton } from "./MidiButton";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  session: Pick<Session, "assets" | "midiFiles" | "selected">;
  close: () => void;
}

/** 音を探す欄の見出し: プロジェクトの音声ファイルの一覧と、MIDI ファイルを開くボタン、閉じるボタン。1 行に収める。 */
export function BrowserHead({ view, session: { assets, midiFiles, selected }, close }: Props) {
  return (
    <div className="chain-head">
      <strong className="browser-title">Sounds</strong>
      <OpButton
        operation="assets_open"
        className="assets-open"
        aria-label="プロジェクトの音声ファイル…"
        title="このプロジェクトの音声ファイルの一覧: 探す・差し替える・片づける"
        onClick={() => {
          assets.show(true);
        }}
      >
        音声ファイル…
      </OpButton>
      <MidiButton view={view} selected={selected} midi={midiFiles.reading} assets={assets} />
      <OpButton operation="cancel" aria-label="音を探す欄を閉じる" title="閉じる" onClick={close}>
        ×
      </OpButton>
    </div>
  );
}
