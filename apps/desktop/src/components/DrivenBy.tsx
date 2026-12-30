import type { ReactNode } from "react";
import { Driven, Swung, Turned } from "../hooks/useDriven";
import { useHeard } from "../hooks/useHeard";
import { PadUnder } from "../hooks/usePadUnder";
import { OutputRate } from "../hooks/useOutputRate";
import { drives } from "../logic/driven";
import { turnedBy } from "../logic/macroMarks";
import { swingsOf } from "../logic/swing";
import type { PadLanding } from "../logic/foundPads";
import type { AudioStatus, View } from "../types";

interface Props {
  view: View;
  /** 音声の状態。まだ読めていなければ null。 */
  audio: AudioStatus | null;
  /** 運んでいる音の下の、パッドのマス。 */
  landing: PadLanding | null;
  children: ReactNode;
}

/**
 * この中の部品に、いま鳴っている音のことを知らせる: つまみは、エンベロープが動かしているか、手が上書きしているか、LFO が揺らしているか、
 * マクロが回していれば、そのことを見せ (曲の配置が替わるところでも、描き直す)、波形は、開いている出力のレートで鳴るとおりに描く。
 */
export function DrivenBy({ view, audio, landing, children }: Props) {
  const heard = useHeard(view);
  return (
    <Driven value={drives(view, heard)}>
      <Swung value={{ view, swings: swingsOf(view, heard) }}>
        <Turned value={turnedBy(view.project)}>
          <OutputRate value={audio?.stream?.sample_rate ?? null}>
            <PadUnder value={landing}>{children}</PadUnder>
          </OutputRate>
        </Turned>
      </Swung>
    </Driven>
  );
}
