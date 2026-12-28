// クリップの中身と、それがいつのものか。表示 (`View`) では、クリップはどれも要約で、最後に変わった revision (`changed_at`) が付く。
// 中身が付くのは、開いている 1 つだけで、付かないこともある (前に渡したときから変わっていない)。
import type { Clip, ClipId, DocumentId, View } from "../types";
import { clipIn, contentOf } from "./clips";

/** クリップの中身と、それがどの文書の、いつのものか。 */
export interface Content {
  document: DocumentId;
  changed_at: number;
  clip: Clip;
}

/** `view` に、クリップ `clip` はあるが、その中身が無い。 */
export const lacks = (view: View, clip: ClipId): boolean =>
  contentOf(view.project, clip) === null && clipIn(view.project, clip) !== null;

/** `view` に、中身 `content` を入れたもの。別の文書のもの・`view` のときの中身ではないものなら、入れない。 */
export function withContent(view: View, content: Content | null): View {
  if (content === null || content.document !== view.document) return view;
  const now = clipIn(view.project, content.clip.id)?.clip;
  return now?.changed_at === content.changed_at ? { ...view, project: { ...view.project, open: content.clip } } : view;
}

/** 表示 `view` に入っている中身。 */
export function contentIn({ document, project }: View): Content | null {
  const { open } = project;
  const at = open && clipIn(project, open.id);
  return open && at ? { document, changed_at: at.clip.changed_at, clip: open } : null;
}
