import { useLibrary } from "../hooks/useLibrary";
import type { PresetActions } from "../hooks/usePresets";
import type { PresetSteps } from "../hooks/usePresetSteps";
import type { NewsPlace } from "../logic/presetNews";
import { omittedText, presetRows, type Place } from "../logic/presetRows";
import { LibraryUnread } from "./LibraryUnread";
import { PresetNote } from "./PresetNote";
import { PresetRows } from "./PresetRows";

interface Props {
  presets: PresetActions;
  /** この欄 (結果を出すところ)。 */
  at: NewsPlace;
  /** 探している名前。 */
  typed: string;
  place: Place;
  steps: PresetSteps;
  load: (name: string) => void;
}

/** 読んだ一覧と、直前の操作の結果。読めなければ、空とは言わずに、その理由と、することを出す。 */
export function PresetList({ presets, at, typed, place, steps, load }: Props) {
  useLibrary(presets, at);
  const { list, unread } = presets;
  if (list === null)
    return unread === null ? (
      <p className="dim">読んでいます…</p>
    ) : (
      <>
        <LibraryUnread
          why={unread}
          elsewhere="音声の設定の Lib "
          reread={() => {
            presets.reread();
          }}
        />
        <PresetNote presets={presets} at={at} />
      </>
    );
  const rows = presetRows(list.presets ?? [], typed, place);
  const omitted = omittedText(list);
  return (
    <>
      {rows.length === 0 ? (
        <p>その名前のプリセットはありません</p>
      ) : (
        <PresetRows rows={rows} steps={steps} load={load} />
      )}
      {omitted !== null && <p className="error">{omitted}</p>}
      <PresetNote presets={presets} at={at} />
    </>
  );
}
