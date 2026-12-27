import { useLibrary } from "../hooks/useLibrary";
import type { PresetActions } from "../hooks/usePresets";
import { newsPlace } from "../logic/presetNews";
import type { View } from "../types";
import { LibraryUnread } from "./LibraryUnread";
import { OpButton } from "./OpButton";
import { PresetNote } from "./PresetNote";

/** 利用者のライブラリのフォルダ: いまの場所、別のフォルダを選ぶ、既定に戻す。読めなければ、その理由と、すること。 */
export function LibraryFolder({ view, presets }: { view: View; presets: PresetActions }) {
  const at = newsPlace(view.document, "folder");
  useLibrary(presets, at);
  const { list, unread } = presets;
  return (
    <div className="library-folder">
      {list !== null && (
        <span className="library-path fit" title={list.folder}>
          {list.folder}
        </span>
      )}
      {list === null && unread === null && <span className="dim">読んでいます…</span>}
      <OpButton
        operation="library_choose"
        title="プリセットを置くフォルダを選ぶ (いまのフォルダの中身は動かさない)"
        onClick={() => {
          presets.choose(view);
        }}
      >
        フォルダを選ぶ…
      </OpButton>
      <OpButton
        operation="library_reset"
        title="既定のフォルダに戻す (いまのフォルダの中身は動かさない)"
        onClick={() => {
          presets.reset(view);
        }}
      >
        既定に戻す
      </OpButton>
      {unread !== null && (
        <LibraryUnread
          why={unread}
          elsewhere="「フォルダを選ぶ…」"
          reread={() => {
            presets.reread();
          }}
        />
      )}
      <PresetNote presets={presets} at={at} />
    </div>
  );
}
