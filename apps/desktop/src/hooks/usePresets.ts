import { useCallback, useMemo, useState } from "react";
import { pickFolder } from "../api";
import { createPresetActs, type PresetAct } from "../logic/presetActs";
import type { Attempting } from "../logic/presetAttempt";
import { newsPlace, type NewsPlace } from "../logic/presetNews";
import * as requests from "../logic/presets";
import { heirsIn, NO_TRAIL, type Heirs, type PresetAim } from "../logic/presetTrail";
import type { DocumentId, View } from "../types";
import { usePresetList, type ListWiring, type PresetListing } from "./usePresetList";
import { usePresetNews, type PresetNotes } from "./usePresetNews";

type SeenPreset = requests.SeenPreset;

/** プリセットとライブラリの操作。どれも依頼 1 つ。`seen` は、押したときに見ていた表示で、`aim` は、押した欄。 */
export interface PresetActions extends Omit<PresetListing, "watch">, Pick<PresetNotes, "news" | "waiting" | "tell"> {
  /** 一覧を使う欄 `at` が出た: 読む。前に出ていたときの結果は片づける。欄が消えたら、返す関数を呼ぶ。 */
  watch: (at: NewsPlace) => () => void;
  /** いまの文書で、当てて入れ替わったデバイスの行き先。 */
  heirs: Heirs;
  load: (seen: View, name: string, aim: PresetAim) => void;
  /** 保存する。置き換えるなら、確かめたもののしるしを添える。 */
  save: (seen: View, as: requests.SaveAs, aim: PresetAim) => void;
  rename: (seen: View, preset: SeenPreset, to: string, aim: PresetAim) => void;
  remove: (seen: View, preset: SeenPreset, aim: PresetAim) => void;
  /** ライブラリのフォルダを、選んでもらう・既定に戻す。 */
  choose: (seen: View) => void;
  reset: (seen: View) => void;
}

interface Wiring extends Attempting, ListWiring {
  /** いまの文書。 */
  document: DocumentId | null;
}

/** プリセットの一覧と操作。`wiring` の関数と列は、作り直されないものであること (useCallback)。 */
export function usePresets({ line, send, shelved, document, ...outside }: Wiring): PresetActions {
  const { read, sendFile, failed, after } = outside;
  const [trail, moved] = useState(NO_TRAIL);
  const { news, waiting, tell, begin } = usePresetNews();
  const [act] = useState(() => createPresetActs({ read, sendFile, failed, after, line, tell, moved }));
  const { reread, watch, ...listing } = usePresetList({ line, send, shelved });

  const actions = useMemo(() => {
    /** ライブラリを変える。送ったら、通らなくても、一覧は替わっているかもしれない。 */
    const shelve = (one: PresetAct) => {
      act(one, (done) => {
        if (done === null || done.fate === "done" || done.sent) reread(true);
      });
    };
    const folder = (seen: View, to: string | null) => {
      const at = newsPlace(seen.document, "folder");
      shelve({ seen, at, build: (now) => requests.folderRequest(to, now) });
    };
    const choose = async (seen: View) => {
      const chosen = await pickFolder();
      if (chosen !== null) folder(seen, chosen);
    };
    return {
      load: (seen: View, name: string, aim: PresetAim) => {
        const at = newsPlace(seen.document, aim);
        const build: PresetAct["build"] = (now, heirs) => requests.loadRequest(name, aim, now, heirs);
        act({ seen, at, aim, loads: true, build }, begin(at, name));
      },
      save: (seen: View, as: requests.SaveAs, aim: PresetAim) => {
        const build: PresetAct["build"] = (now, heirs) => requests.saveRequest(as, aim, now, heirs);
        shelve({ seen, at: newsPlace(seen.document, aim), aim, build });
      },
      rename: (seen: View, preset: SeenPreset, to: string, aim: PresetAim) => {
        const at = newsPlace(seen.document, aim);
        shelve({ seen, at, build: (now) => requests.renameRequest(preset, to, now) });
      },
      remove: (seen: View, preset: SeenPreset, aim: PresetAim) => {
        const at = newsPlace(seen.document, aim);
        shelve({ seen, at, build: (now) => requests.deleteRequest(preset, now) });
      },
      choose: (seen: View) => {
        choose(seen).catch((error: unknown) => {
          tell(newsPlace(seen.document, "folder"), { bad: true, texts: [String(error)] });
        });
      },
      reset: (seen: View) => {
        folder(seen, null);
      },
    };
  }, [act, begin, reread, tell]);

  const open = useCallback(
    (at: NewsPlace) => {
      tell(at, null);
      return watch();
    },
    [tell, watch],
  );
  return { ...listing, reread, watch: open, ...actions, news, waiting, tell, heirs: heirsIn(trail, document) };
}
