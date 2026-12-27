import { useBrowsing } from "../hooks/useBrowsing";
import { useFound } from "../hooks/useFound";
import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { FoundSound } from "./FoundSound";
import { OpButton } from "./OpButton";
import { SoundFolders } from "./SoundFolders";
import { SoundResults } from "./SoundResults";
import { SearchInput } from "./TextFields";

interface Props {
  session: Pick<Session, "sounds" | "scan" | "cancelJob" | "assets" | "selected">;
  view: View;
  close: () => void;
}

/** 音を探す欄: 見るフォルダ、探す言葉、見つけた音、選んだ音。画面の右の、トラックの欄と同じところに出る。 */
export function BrowserPanel({ session, view, close }: Props) {
  const { sounds, scan, cancelJob } = session;
  const { root, target, add } = useBrowsing(sounds, close);
  const { found, targets, importing } = useFound(root, session, view);
  return (
    <section ref={root} className="chain" aria-label="音を探す" {...target}>
      <div className="chain-head">
        <strong className="fit">Sounds</strong>
        <OpButton operation="cancel" aria-label="音を探す欄を閉じる" title="閉じる" onClick={close}>
          ×
        </OpButton>
      </div>
      <div className="presets">
        <SoundFolders sounds={sounds} scan={scan} cancel={cancelJob} add={add} />
        <div className="found-search" {...found.field}>
          <SearchInput focused label="音を名前とフォルダで探す" value={sounds.list.words} onChange={sounds.search} />
        </div>
        <SoundResults sounds={sounds} scanning={scan !== null} found={found} />
        {found.choice !== null && (
          <FoundSound
            choice={found.choice}
            jobs={sounds.jobs}
            targets={targets}
            importing={importing}
            land={found.land}
          />
        )}
      </div>
    </section>
  );
}
