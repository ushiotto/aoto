import type { FoundGrip } from "../hooks/useFoundDrag";
import type { FoundList } from "../hooks/useFoundList";
import type { SoundActions } from "../hooks/useSounds";
import { plain } from "../logic/plainText";
import { foundText, isListed } from "../logic/sounds";
import { OpButton } from "./OpButton";
import { SoundFilters } from "./SoundFilters";
import { SoundRows } from "./SoundRows";

interface Props {
  sounds: SoundActions;
  /** フォルダを調べているか。 */
  scanning: boolean;
  found: FoundList;
  grip: FoundGrip;
}

/** 絞る欄と、見つけた音と、いまの状態 1 つ (見つけた数、読んでいること、探せない理由と、すること)。 */
export function SoundResults({ sounds, scanning, found, grip }: Props) {
  const { list, filter, again, need } = sounds;
  const { state, matched } = list;
  const text = foundText(list, scanning);
  return (
    <>
      <SoundFilters filter={list.filter} change={filter} />
      {typeof state === "object" && (
        <div className="sound-unread">
          <p className="error" role="alert">
            {plain(state.why)}
          </p>
          <OpButton operation="sound_retry" title="はじめから探し直す" onClick={again}>
            もう 1 度探す
          </OpButton>
        </div>
      )}
      {text !== null && <output className="dim">{text}</output>}
      {isListed(list) && <SoundRows sounds={list.sounds} matched={matched} need={need} found={found} grip={grip} />}
    </>
  );
}
