// Rust から生成された型 (src/bindings/) の唯一の入口。型が増えても、ここは書き換えなくてよい。
// 再生成: scripts/gen-types.sh
export type * from "./bindings/index";

// 画面が受け取るプロジェクトでは、クリップは要約で、中身があるのは、開いている 1 つ (`Project.open`) だけ。画面で「プロジェクト」と言えば、
// いつもこれのこと。中身の全部を持つ形 (プロジェクトファイルと CLI の答え) は、画面には届かない。
//
// アプリから届いたままの表示は `SentView`。画面が使う表示 (`View`) は、それに、曲の並びを入れたもの (src/logic/songContent.ts)。
export type { DrawnProject as Project, DrawnTrack as Track, DrawnView as View } from "./logic/songContent";
export type { View as SentView } from "./bindings/index";
// 中身の全部を持つ形。CLI の答えとプロジェクトファイルのもので、画面では、テストの「アプリ役」だけが使う。
export type { Project as WholeProject, Track as WholeTrack } from "./bindings/index";
