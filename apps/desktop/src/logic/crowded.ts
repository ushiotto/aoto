import type { AudioStatus, Project } from "../types";
import { longSoundTexts } from "./audioText";
import type { Chosen } from "./picked";
import { opensBelow } from "./slots";

/**
 * 低い窓では、帯の音作りのつまみを出したままだと入りきらないか: 下の欄が開いているか、開いている音声の設定の欄に、長い音の知らせが並んでいる。
 * `settings` は、音声の設定の欄が見せている状態。閉じていれば null。
 */
export const isCrowded = (project: Project, selected: Chosen | null, settings: AudioStatus | null): boolean =>
  opensBelow(project, selected) || longSoundTexts(settings).length > 0;
