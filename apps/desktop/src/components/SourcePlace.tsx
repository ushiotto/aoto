import type { ReactNode } from "react";
import { useSourceUnder } from "../hooks/usePadUnder";
import { sourceAttribute } from "../logic/foundSource";
import type { Track } from "../types";

/** 音の入る音源の中身 (サンプラーかウェーブテーブル) の囲み。音を探す欄から運んできた音を、ここで離せる。離す前に、何が起きるかを見せる。 */
export function SourcePlace({ track, children }: { track: Track; children: ReactNode }) {
  const under = useSourceUnder();
  const landing = under?.track === track.id ? under : null;
  const mark = landing?.isRefused === true ? "refused" : "landing";
  return (
    <div className={`source-place${landing === null ? "" : ` ${mark}`}`} {...sourceAttribute(track.id)}>
      {children}
      {landing !== null && (
        <span className="source-told fit" title={landing.label}>
          {landing.label}
        </span>
      )}
    </div>
  );
}
