import type { ReactNode } from "react";
import { Driven } from "../hooks/useDriven";
import { OutputRate } from "../hooks/useOutputRate";
import { drives } from "../logic/driven";
import type { AudioStatus, View } from "../types";

interface Props {
  view: Pick<View, "project" | "playhead">;
  /** 音声の状態。まだ読めていなければ null。 */
  audio: AudioStatus | null;
  children: ReactNode;
}

/**
 * この中の部品に、いま鳴っている音のことを知らせる: つまみは、エンベロープが動かしているか、手が上書きしていれば、そのことを見せ、
 * 波形は、開いている出力のレートで鳴るとおりに描く。
 */
export const DrivenBy = ({ view, audio, children }: Props) => (
  <Driven value={drives(view)}>
    <OutputRate value={audio?.stream?.sample_rate ?? null}>{children}</OutputRate>
  </Driven>
);
