import type { ReactNode } from "react";
import { Driven, Swung, Turned } from "../hooks/useDriven";
import { OutputRate } from "../hooks/useOutputRate";
import { drives } from "../logic/driven";
import { turnedBy } from "../logic/macroMarks";
import { swingsOf } from "../logic/swing";
import type { AudioStatus, View } from "../types";

interface Props {
  view: View;
  /** 音声の状態。まだ読めていなければ null。 */
  audio: AudioStatus | null;
  children: ReactNode;
}

/**
 * この中の部品に、いま鳴っている音のことを知らせる: つまみは、エンベロープが動かしているか、手が上書きしているか、LFO が揺らしているか、
 * マクロが回していれば、そのことを見せ、波形は、開いている出力のレートで鳴るとおりに描く。
 */
export const DrivenBy = ({ view, audio, children }: Props) => (
  <Driven value={drives(view)}>
    <Swung value={{ view, swings: swingsOf(view) }}>
      <Turned value={turnedBy(view.project)}>
        <OutputRate value={audio?.stream?.sample_rate ?? null}>{children}</OutputRate>
      </Turned>
    </Swung>
  </Driven>
);
