// キーの無い操作のうち、MIDI ファイル (src/logic/keylessRecording.ts の続き)。
import { request, screenOnly } from "./keyPress";

export const MIDI_FILES = [
  request(
    "midi_file_open",
    "空のスロットに置く MIDI ファイルを選んで、読む (音を探す欄か、空のスロットの欄から)",
    ["midi_read"],
    "aoto --live midi-read <FILE>",
  ),
  screenOnly(
    "midi_track",
    "置くトラックを、ファイルの中から選ぶ",
    "選ぶだけで、まだ何も送らない (CLI では、aoto midi-import の --from)",
  ),
  request(
    "midi_place",
    "選んだトラックのノートを、空のスロットに置く",
    ["midi_import"],
    "aoto --live midi-import <FILE> <TRACK> <SCENE> --from <N>",
  ),
  request(
    "midi_export_clip",
    "開いているクリップのノートを、MIDI ファイルに書く",
    ["midi_export"],
    "aoto --live midi-export <OUT> <TRACK> <SCENE>",
  ),
  request(
    "midi_export_song",
    "曲に並べたノートを、MIDI ファイルに書く",
    ["midi_export"],
    "aoto --live midi-export <OUT> --song",
  ),
  screenOnly(
    "midi_news_close",
    "MIDI ファイルの結果を片づける",
    "読んだ結果を画面から消すだけで、置いたノートも書いたファイルも変えない",
  ),
] as const;
