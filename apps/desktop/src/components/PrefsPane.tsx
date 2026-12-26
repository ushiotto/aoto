import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { LibraryFolder } from "./LibraryFolder";
import { Mappings } from "./Mappings";
import { Preferences } from "./Preferences";

/** 音声の設定の欄を、画面の状態と操作につなぐ。割り当てとライブラリの面は、文書を見て依頼を送る。 */
export function PrefsPane({ view, session }: { view: View; session: Session }) {
  const { run, sound, takes } = session;
  return (
    <Preferences
      library={<LibraryFolder view={view} presets={session.presets} />}
      mappings={<Mappings view={view} send={sound.send} run={run} />}
      audio={session.audio}
      setAudio={sound.set}
      restartAudio={sound.restart}
      showTakes={() => {
        takes.show(true);
      }}
      send={sound.send}
      close={() => {
        sound.show(false);
      }}
    />
  );
}
