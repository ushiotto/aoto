import { useBrowsing } from "../hooks/useBrowsing";
import { useFound } from "../hooks/useFound";
import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { FoundPads } from "./FoundPads";
import { FoundSound } from "./FoundSound";
import { OpButton } from "./OpButton";
import { SoundFolders } from "./SoundFolders";
import { SoundResults } from "./SoundResults";
import { SearchInput } from "./TextFields";

interface Props {
  session: Pick<
    Session,
    "sounds" | "assets" | "scan" | "cancelJob" | "imports" | "selected" | "sound" | "audio" | "run"
  >;
  view: View;
  meters: Parameters<typeof FoundSound>[0]["meters"];
  grip: Parameters<typeof SoundResults>[0]["grip"];
  close: () => void;
}

/** 音を探す欄: 見るフォルダ、探す言葉、見つけた音、選んだ音。画面の右の、トラックの欄と同じところに出る。 */
export function BrowserPanel({ session, view, meters, grip, close }: Props) {
  const { sounds, scan, cancelJob } = session;
  const { root, target, add } = useBrowsing(sounds, close);
  const found = useFound(root, session, view);
  const { choice } = found.list;
  return (
    <section ref={root} className="chain" aria-label="音を探す" {...target}>
      <div className="chain-head">
        <strong className="browser-title">Sounds</strong>
        <OpButton
          operation="assets_open"
          className="assets-open"
          title="このプロジェクトの音声ファイルの一覧: 探す・差し替える・片づける"
          onClick={() => {
            session.assets.show(true);
          }}
        >
          プロジェクトの音声ファイル…
        </OpButton>
        <OpButton operation="cancel" aria-label="音を探す欄を閉じる" title="閉じる" onClick={close}>
          ×
        </OpButton>
      </div>
      <div className="presets">
        <SoundFolders sounds={sounds} scan={scan} cancel={cancelJob} add={add} />
        <div className="found-search" {...found.list.field}>
          <SearchInput focused label="音を名前とフォルダで探す" value={sounds.list.words} onChange={sounds.search} />
        </div>
        <SoundResults sounds={sounds} scanning={scan !== null} found={found.list} grip={grip} />
        <FoundPads view={view} found={found} session={session} />
        {choice !== null && <FoundSound choice={choice} found={found} meters={meters} />}
      </div>
    </section>
  );
}
