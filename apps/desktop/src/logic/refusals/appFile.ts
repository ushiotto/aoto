// アプリ自身の断りのうち、ファイルとフォルダのもの (取り込み、開く、保存、書き出し、音のフォルダ) の文。
import type { AppReason, DiskRefusal, SampleStatus } from "../../types";
import { formatBytes } from "../bytes";
import { JOB_NAMES } from "../jobNames";
import { plain } from "../plainText";

/** 名前を、カギ括弧に入れて。 */
export const quoted = (name: string): string => `「${plain(name)}」`;
/** 場所の最後の名前。すべては、英語の文 (ポインターを重ねると出る) にある。 */
const named = (path: string): string => quoted(path.replace(/\/+$/u, "").split("/").at(-1) ?? path);

const DISK: Readonly<Record<DiskRefusal, string>> = {
  forbidden: "許可がありません。アクセス権を確かめてください",
  not_allowed:
    "macOS が断りました。ファイルがロックされていないかと、システム設定の「プライバシーとセキュリティ」を確かめてください",
  full: "ディスクの空きが足りません。空けてから、もう 1 度試してください",
  gone: "見つかりません。消えたか、ディスクが外れています",
  read_only: "書き込めないディスクです",
  not_answering: "ディスクが答えません。つながっているか確かめてください",
  other: "ディスクの読み書きに失敗しました",
};

/** 鳴らしながら読んでいた音が、途中でどうなったか。 */
const LOST: Readonly<Partial<Record<SampleStatus, string>>> = {
  missing: "ファイルが見つからなくなりました",
  damaged: "ファイルの中身が、途中で変わりました",
  no_memory: "メモリが足りなくなりました",
};

/** ディスクが断った理由と、すること。どのファイルかは言わない。 */
export const diskText = (why: DiskRefusal): string => DISK[why];

const INPUT = [
  "disk",
  "project_not_read",
  "not_a_file",
  "unsupported_sound",
  "broken_sound",
  "sound_out_of_range",
  "large_file",
  "several_refused",
  "newer_project",
  "not_a_project",
  "unreadable_midi",
] as const;
const OUTPUT = [
  "managed_place",
  "foreign_file",
  "over_project",
  "no_room",
  "changed_meanwhile",
  "file_busy",
  "folder_exists",
  "stems_need_folder",
  "long_export",
  "empty_range",
  "sound_not_read",
  "sound_not_heard",
  "save_running",
  "job_running",
  "saves_stuck",
  "place_not_answering",
  "saved_without_new_sounds",
] as const;
const FOLDER = ["folder_listed", "folder_nested", "too_many_folders", "not_a_folder", "own_place"] as const;
type Input = Extract<AppReason, { name: (typeof INPUT)[number] }>;
type Output = Extract<AppReason, { name: (typeof OUTPUT)[number] }>;
type Folder = Extract<AppReason, { name: (typeof FOLDER)[number] }>;
type FileReason = Input | Output | Folder;
const among = (names: readonly string[], why: AppReason): boolean => names.includes(why.name);
const isInput = (why: AppReason): why is Input => among(INPUT, why);
const isOutput = (why: AppReason): why is Output => among(OUTPUT, why);
const isFolder = (why: AppReason): why is Folder => among(FOLDER, why);
export const isOfFile = (why: AppReason): why is FileReason => isInput(why) || isOutput(why) || isFolder(why);

/** 1 度に 1 つの仕事が、どこで進んでいるか。終わらないのは、そのディスクが答えないからかもしれない。 */
function busyText({ kind, places }: Extract<Output, { name: "job_running" }>["of"]): string {
  const at = places.map((path) => named(path)).join("か");
  const waits = at === "" ? "" : `。終わらなければ、${at}のディスクが答えないのかもしれません`;
  return `${JOB_NAMES[kind]}が進んでいるので、始めていません${waits}。編集と演奏、同じ場所への保存は続けられます。待つか、下の帯でやめてください`;
}

function outputText(why: Output): string {
  switch (why.name) {
    case "managed_place":
      return `${named(why.of.path)}は、aoto が片づけるフォルダの中です。別の場所を選んでください`;
    case "foreign_file":
      return `${named(why.of.path)}は、aoto が作ったものではないので、触っていません。よけるか消してから、もう 1 度試してください`;
    case "over_project":
      return "開いているプロジェクトのファイルには書き出せません。別の名前にしてください";
    case "no_room":
      return `ディスクの空きが足りません。${formatBytes(why.of.needed)} 要りますが、空きは ${formatBytes(why.of.free)} です。何も書いていません`;
    case "changed_meanwhile":
      return `${named(why.of.path)}が、書き出しの途中でほかのソフトに変えられました。そちらを残したので、別の名前で書き出してください`;
    case "file_busy":
      return `${named(why.of.path)}には、ほかの aoto が書き出しています。終わるのを待つか、別の名前にしてください`;
    case "folder_exists":
      return `${named(why.of.path)}は、もうあります。ステムは新しいフォルダに書くので、別の名前にしてください`;
    case "stems_need_folder":
      return "ステムはフォルダに書き出します。名前から「.wav」を外してください";
    case "long_export":
      return `${Math.ceil(why.of.seconds)} 秒になり、1 つの WAV に入る ${Math.floor(why.of.most)} 秒を超えます。範囲を短くするか、ビット数かサンプルレートを下げてください`;
    case "empty_range":
      return "書き出す範囲が空です。終わりを、始まりより後にしてください";
    case "sound_not_read":
      return `${quoted(why.of.name)}は上限に入らないので、鳴らしながら読んでいましたが、${LOST[why.of.why] ?? "途中で読めなくなりました"}。何も書いていません`;
    case "sound_not_heard":
      return `${quoted(why.of.name)}を終わりまで読めないので、テンポは分かりません。${LOST[why.of.why] ?? "途中で読めなくなりました"}`;
    case "save_running":
      return `${named(why.of.path)}への前の保存が、まだ終わっていません。待つか、下の帯でやめるか、別の場所に保存してください`;
    case "job_running":
      return busyText(why.of);
    case "saves_stuck":
      return `答えないディスクへの保存が ${why.of.count} 個残っているので、始めていません。ディスクをつなぎ直すか、外してください`;
    case "place_not_answering":
      return `${named(why.of.path)}のディスクが答えないので、何もしていません。つなぎ直すか、別の場所を選んでください`;
    case "saved_without_new_sounds":
      return `${named(why.of.path)}に書きましたが、そのあいだに足した音は、そこに入っていません。もう 1 度、同じ場所に保存してください`;
    default:
      return why satisfies never;
  }
}

function folderText(why: Folder): string {
  switch (why.name) {
    case "folder_listed":
      return `${named(why.of.path)}は、もう音のフォルダに入っています`;
    case "folder_nested":
      return `${named(why.of.path)}と${named(why.of.other)}は、片方がもう片方の中にあります。同じ音が 2 度並ぶので、足していません`;
    case "too_many_folders":
      return `音のフォルダは ${why.of.most} 個までです。足す前に、1 つ外してください`;
    case "not_a_folder":
      return `${named(why.of.path)}は、中を見られるフォルダではありません`;
    case "own_place":
      return `${named(why.of.folder)}の中に、aoto が自分の設定を置く場所があります。それを含まないフォルダを選んでください`;
    default:
      return why satisfies never;
  }
}

function severalText({ of: { of, refused, first } }: Extract<Input, { name: "several_refused" }>): string {
  const count = `${of} 個のうち ${refused} 個を取り込めないので、どれも取り込んでいません`;
  // 中は、いつもファイル 1 つの理由。
  return first === null || !isOfFile(first) ? count : `${count}。${fileText(first)}`;
}

function inputText(why: Input): string {
  switch (why.name) {
    case "disk":
      return `${named(why.of.path)}: ${DISK[why.of.why]}`;
    case "project_not_read":
      return `取り戻す作業のファイル${named(why.of.path)}を見られません: ${DISK[why.of.why]}`;
    case "not_a_file":
      return `${named(why.of.path)}は、ファイルではありません`;
    case "unsupported_sound":
      return `${named(why.of.path)}は、読めない形式です。WAV に直してから取り込んでください`;
    case "broken_sound":
      return `${named(why.of.path)}は、壊れているか、途中で切れています`;
    case "sound_out_of_range":
      return `${named(why.of.path)}は、長さ・チャンネル数・サンプルレートのどれかが、使える範囲の外です`;
    case "large_file":
      return `${named(why.of.path)}は、大きすぎます。${formatBytes(why.of.most)} までです`;
    case "several_refused":
      return severalText(why);
    case "newer_project":
      return `${named(why.of.path)}は、新しい版の aoto で作られています。aoto を更新してください`;
    case "not_a_project":
      return `${named(why.of.path)}は、壊れているか、aoto のプロジェクトではありません`;
    case "unreadable_midi":
      return `${named(why.of.path)}は、読める MIDI ファイルではありません`;
    default:
      return why satisfies never;
  }
}

export function fileText(why: FileReason): string {
  if (isFolder(why)) return folderText(why);
  return isInput(why) ? inputText(why) : outputText(why);
}
