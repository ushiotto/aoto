import type { SessionState } from "../logic/session";
import { useAudio, type Audio } from "./useAudio";
import { useDocumentSession, type DocumentSession } from "./useDocumentSession";
import { useKeyboard } from "./useKeyboard";
import { useKeys, type OwnKeys } from "./useKeys";
import { useMidi, type Midi } from "./useMidi";
import { usePanes, type Panes } from "./usePanes";
import { useModal } from "./useModal";
import { useStores, type Stores } from "./useStores";

export { Keys } from "./useKeys";

export interface Session
  extends
    SessionState,
    Stores,
    Panes,
    Pick<
      DocumentSession,
      | "run"
      | "grasp"
      | "roll"
      | "showChain"
      | "showSong"
      | "showLine"
      | "runFile"
      | "chooseClose"
      | "chooseConflict"
      | "recoveries"
      | "performed"
      | "overdub"
      | "moving"
      | "select"
      | "lift"
    > {
  /**
   * 音声の設定の操作。音声は文書の外にあるので、知らせを受け取りはじめるのも、状態を読むのも、ここで 1 度だけ
   * (文書が替わって画面の部品が作り直されても、読み直さない)。
   */
  sound: Audio;
  midi: Midi;
  /** 人が選んだキー。 */
  keys: OwnKeys;
  /** ダイアログが出ていて、うしろの画面が操作できないか。キーと、画面の `inert` が、同じこの値を見る。 */
  modal: boolean;
}

/** 画面全体の状態と、それを動かす操作: 文書の操作 (src/hooks/useDocumentSession.ts) と、音声の設定の操作。 */
export function useSession(): Session {
  const { send, notice, read, sendFile, line, after, failed, ...session } = useDocumentSession();
  const sound = useAudio({ send, notice, preferences: session.preferences, audio: session.audio });
  const midi = useMidi(sound.send, session.view);
  const panes = usePanes({ send, notice });
  const stores = useStores({ read, sendFile, send, line, after, notice, failed, session });
  const modal = useModal(session);
  // キーの操作は、ボタンと同じ口 (run / runFile) を通る (src/hooks/useKeyboard.ts)。
  const keys = useKeys({ send, keyed: session.keyed, ready: session.view !== null, listed: session.shortcuts });
  useKeyboard({
    operations: keys.operations,
    view: session.view,
    selected: session.selected,
    lifted: session.lifted,
    modal,
    preferences: session.preferences,
    run: session.run,
    roll: session.roll,
    runFile: session.runFile,
    select: session.select,
    lift: session.lift,
    showPreferences: sound.show,
    showShortcuts: panes.showShortcuts,
    showSong: session.showSong,
    showExport: () => {
      stores.exports.show(true);
    },
  });
  return { ...session, sound, midi, keys, ...stores, ...panes, modal };
}
