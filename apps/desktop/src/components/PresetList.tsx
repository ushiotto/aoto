import { useLibrary } from "../hooks/useLibrary";
import type { PresetActions } from "../hooks/usePresets";
import type { PresetSteps } from "../hooks/usePresetSteps";
import { omittedText, presetRows, type Place } from "../logic/presetRows";
import { LibraryUnread } from "./LibraryUnread";
import { PresetNote } from "./PresetNote";
import { PresetRows } from "./PresetRows";

interface Props {
  presets: PresetActions;
  /** 探している名前。 */
  typed: string;
  place: Place;
  steps: PresetSteps;
  load: (name: string) => void;
}

/** 読んだ一覧と、直前の操作の結果。読めなければ、空とは言わずに、その理由と、することを出す。 */
export function PresetList({ presets, typed, place, steps, load }: Props) {
  useLibrary(presets);
  const { list, unread, news } = presets;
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
        <PresetNote news={news} />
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
      <PresetNote news={news} />
    </>
  );
}
