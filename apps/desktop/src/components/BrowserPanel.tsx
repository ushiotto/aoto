import { useBrowsing } from "../hooks/useBrowsing";
import type { Session } from "../hooks/useSession";
import { OpButton } from "./OpButton";
import { SoundFolders } from "./SoundFolders";
import { SoundResults } from "./SoundResults";
import { SearchInput } from "./TextFields";

interface Props {
  session: Pick<Session, "sounds" | "scan" | "cancelJob">;
  close: () => void;
}

/** 音を探す欄: 見るフォルダ、探す言葉、見つけた音。画面の右の、トラックの欄と同じところに出る。 */
export function BrowserPanel({ session, close }: Props) {
  const { sounds, scan, cancelJob } = session;
  const { root, target, add } = useBrowsing(sounds, close);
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
        <SearchInput focused label="音を名前とフォルダで探す" value={sounds.list.words} onChange={sounds.search} />
        <SoundResults sounds={sounds} scanning={scan !== null} />
      </div>
    </section>
  );
}
