import type { ComponentProps, ReactNode } from "react";
import { Beaten, Driven, Swung, Turned } from "../hooks/useDriven";
import { useHeard } from "../hooks/useHeard";
import { LongReads } from "../hooks/useLongTempo";
import { PadUnder, SourceUnder } from "../hooks/usePadUnder";
import { OutputRate } from "../hooks/useLoopHits";
import { beatens, drives } from "../logic/driven";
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
  /** その下の、音源の中身。 */
  sourced: ComponentProps<typeof SourceUnder>["value"];
  /** 音を読む仕事を頼む口と、そのいま。 */
  reads: ComponentProps<typeof LongReads>["value"];
  children: ReactNode;
}

/**
 * この中の部品に、いま鳴っている音のことを知らせる: つまみは、エンベロープが動かしているか、手が上書きしているか、LFO が揺らしているか、
 * マクロが回していれば、そのことを見せ (曲の配置が替わるところでも、描き直す)、波形は、開いている出力のレートで鳴るとおりに描く。
 */
export function DrivenBy({ view, audio, landing, sourced, reads, children }: Props) {
  const heard = useHeard(view);
  return (
    <Driven value={drives(view, heard)}>
      <Swung value={{ view, swings: swingsOf(view, heard) }}>
        <Turned value={turnedBy(view.project)}>
          <Beaten value={beatens(view, heard)}>
            <OutputRate value={audio?.stream?.sample_rate ?? null}>
              <PadUnder value={landing}>
                <SourceUnder value={sourced}>
                  <LongReads value={reads}>{children}</LongReads>
                </SourceUnder>
              </PadUnder>
            </OutputRate>
          </Beaten>
        </Turned>
      </Swung>
    </Driven>
  );
}
