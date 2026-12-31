import { Workspace } from "./components/Workspace";
import { useSession } from "./hooks/useSession";

/**
 * 画面の根。文書ごとに、画面の部品をまるごと作り直す (`key` が文書の名前): 部品が持つ編集中の状態
 * (削除の確認、書きかけの名前、ドラッグ、ピアノロールの表示範囲) は、文書が替わると必ず消える。
 * 前の文書で始めた操作が、替わった先の文書に当たらない。部品は、この下にだけ置く (src/test/structure.test.ts)。
 */
export function App() {
  const session = useSession();
  const { view, closing } = session;
  if (!view) {
    // まだ何も描けないので、閉じられなかった理由も、ここに出す (もう 1 度閉じられる)。
    const stopped = closing.phase === "aborted" ? closing.reason : undefined;
    const { error, full } = session.last;
    return (
      <div className="loading" title={stopped === undefined ? full : undefined}>
        {stopped ?? error ?? "loading…"}
      </div>
    );
  }
  return <Workspace key={view.document} view={view} session={session} />;
}
