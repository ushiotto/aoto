import type { SessionState } from "../logic/session";
import { useAudio, type Audio } from "./useAudio";
import { useDocumentSession, type DocumentSession } from "./useDocumentSession";

export interface Session extends SessionState, Pick<DocumentSession, "run" | "runFile" | "select"> {
  /**
   * 音声の設定の操作。音声は文書の外にあるので、知らせを受け取りはじめるのも、状態を読むのも、ここで 1 度だけ
   * (文書が替わって画面の部品が作り直されても、読み直さない)。
   */
  sound: Audio;
}

/** 画面全体の状態と、それを動かす操作: 文書の操作 (src/hooks/useDocumentSession.ts) と、音声の設定の操作。 */
export function useSession(): Session {
  const { send, notice, ...session } = useDocumentSession();
  const sound = useAudio({ send, notice, preferences: session.preferences, audio: session.audio });
  return { ...session, sound };
}
