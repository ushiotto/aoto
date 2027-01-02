// 開いているクリップの中身の、ただ 1 つの持ち主。読み方・待ち方・持ち方は、曲の時間の線と同じ (src/logic/openPart.ts)。
import type { ClipId, View } from "../types";
import { contentIn, withContent, type Content } from "./clipContent";
import { clipIn } from "./clips";
import { createOpenPart, type Kind, type OpenPartDeps, type Part } from "./openPart";
import type { Outcome } from "./refusal";
import type { ClipRequest } from "./request";
import { isUnknown, openClip, type Chosen } from "./slots";

export interface OpenClip {
  /** 画面が `view` で、スロットか配置 `selected` のクリップを開いている。中身が無ければ、届くまで読む。 */
  want: (view: View | null, selected: Chosen | null) => void;
  /** 画面に届いた表示に、開いているクリップの中身を入れて返す。待たない。 */
  seen: (view: View) => View;
  /** 送る依頼の元にする表示 `view` に、クリップ `clip` の、`view` のときの中身を足す。もう読めなければ null。 */
  forSending: (view: View, clip: ClipId) => Promise<View | null>;
}

export interface OpenClipDeps extends OpenPartDeps {
  /** クリップを読む。答えは、読んだときの表示に、その中身を付けたもの。 */
  read: (request: ClipRequest) => Promise<Outcome>;
}

const CLIP: Kind<Content> = { keyOf: ({ clip }) => String(clip.id), contentIn, withContent };

export function createOpenClip({ read, ...deps }: OpenClipDeps): OpenClip {
  const owner = createOpenPart(CLIP, deps);
  const partOf = (clip: ClipId): Part => ({
    key: String(clip),
    changedAt: ({ project }) => clipIn(project, clip)?.clip.changed_at ?? null,
    read: ({ project }) => {
      const track = clipIn(project, clip)?.track.id;
      return track === undefined ? null : read({ op: "clip_detail", track: { id: track }, scene: { clip } });
    },
  });
  return {
    want(view, selected) {
      // どのクリップかが分からないあいだは、開いているものを替えない。
      if (view && isUnknown(view.project, selected)) return;
      const clip = view && openClip(view.project, selected)?.clip.id;
      owner.want(view, clip === null || clip === undefined ? null : partOf(clip));
    },
    seen: owner.seen,
    forSending: (view, clip) => owner.forSending(view, partOf(clip)),
  };
}
