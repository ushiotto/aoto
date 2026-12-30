//! 利用者のライブラリ: プリセットの一覧と、プリセットの依頼がしたこと。
//!
//! ここにあるのは型だけ。ファイルの読み書きは `aoto_file::library`、プロジェクトへの当て方は `aoto_app::presets`。

use aoto_core::{ChainPart, DeviceKind};
use serde::{Deserialize, Serialize};

/// プリセットの依頼 (`preset_*` と `library_set`) への答え。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PresetReport {
    /// ライブラリのフォルダ。まだなくてもよい (初めて保存するときに作る)。
    pub folder: String,
    /// `preset_list` の答え。aoto に入っているものが先で、そのあとは名前の順。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub presets: Option<Vec<PresetEntry>>,
    /// 多すぎるので、並べなかった数。0 なら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub omitted: u32,
    /// 何をしたか。`preset_list` の答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub done: Option<PresetDone>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde が、参照を渡す関数を求める"
)]
const fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// 並べた自分のプリセットのしるし: どのライブラリのフォルダの、どのファイルの、どの中身か。比べるだけのもの。
///
/// 消す・名前を変える・置き換える依頼に、`preset_list` の答えのものをそのまま添える。アプリは、ライブラリの排他を取ってから、いまの
/// ものと比べ、違えば何も変えずに断る: 確かめたものと同じ名前の、別のものには届かない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(transparent)]
pub struct PresetSeen(pub String);

impl From<String> for PresetSeen {
    fn from(token: String) -> Self {
        Self(token)
    }
}

impl std::fmt::Display for PresetSeen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// 並べたプリセット 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PresetEntry {
    /// `preset_load` などに、そのまま書く名前。`factory:` で始まるものは、aoto に入っているもの。
    pub name: String,
    /// 消す・名前を変える・置き換えるときに添えるしるし。それができないもの (aoto に入っているもの、読めないもの) には、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub seen: Option<PresetSeen>,
    pub state: PresetState,
    /// 何のプリセットか。読めなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub kind: Option<PresetKind>,
    /// 入っているデバイス。チェーンの順。
    pub devices: Vec<DeviceKind>,
    /// 入っているラックの数。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub racks: u32,
    /// 入っているドラムのパッドの数。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub pads: u32,
    /// サンプラーの音の名前。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sound: Option<String>,
    /// 音の状態 (`ready`・`sound_damaged`) を、どこまで見て言っているか。並べるときに見るのは長さだけ (`length`) なので、`ready` でも、
    /// 中身が壊れていて、当てるときに断ることがある。`header` と `content` は、このアプリが当てるときに読んだ結果で、音のファイルが
    /// そのあと変わっていないあいだだけ。音がいくつもあれば (ドラムのパッド)、いちばん困るもの、困るものがなければ、いちばん浅く見たもの。音が要らない・ない・調べられないなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sound_checked: Option<SoundDepth>,
    /// 使えないなら、その理由。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
    /// 中身からして当たらないところ。どの文書でも同じなので、並べたあとに編集しても古くならない。いまの文書しだいの断り
    /// (デバイスが多すぎる、など) は、読み込みの答えが言う。どこにでも当たるか、中身を読めなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PresetMisfit>>", optional))]
    pub misfits: Vec<PresetMisfit>,
}

/// 何のプリセットか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PresetKind {
    /// デバイス 1 つ。
    Device,
    /// チェーン 1 本。
    Chain,
    /// ラック 1 つ。
    Rack,
}

/// プリセットが当たらないところと、その理由 (`preset_load` の断りと同じ文)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PresetMisfit {
    /// これらのチェーンには、どう頼んでも当たらない。
    pub hosts: Vec<PresetHost>,
    /// 当たるチェーンでも、これらの部分のデバイスとは置き換えられない (`replaces`)。
    pub parts: Vec<ChainPart>,
    /// 当たるチェーンでも、ラックとは置き換えられない (`replaces_rack`)。置き換えられるなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub rack: bool,
    pub reason: String,
}

/// チェーンの持ち主の種類: トラックの役割か、マスター。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PresetHost {
    Track,
    Audio,
    Return,
    Group,
    Master,
}

/// プリセットの音を、どこまで見たか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SoundDepth {
    /// あるかと、長さだけ。
    Length,
    /// ヘッダーまで。使えなかったので、その先は読んでいない。
    Header,
    /// 終わりまで読んで、中身の指紋を比べた。
    Content,
}

/// プリセットを使えるか。使えないものは、読み込みも、置き換えも、名前の変更も、消すのも断る。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PresetState {
    /// 使えないと分かっているところがない。音をどこまで見たかは [`PresetEntry::sound_checked`]。
    Ready,
    /// 新しい aoto が書いたもの。
    Newer,
    Unreadable,
    /// 読めるが、音がライブラリにない。読み込みだけを断る。
    SoundMissing,
    /// 読めるが、ライブラリにある音が、プリセットの言う音ではない (長さか中身が違う、ヘッダーが使えない)。読み込みだけを断る。
    SoundDamaged,
    /// 読めるが、音のファイルを調べられない (権限がない、ファイルではない、など)。読み込みは断るかもしれない。
    SoundUnreadable,
}

/// プリセットの依頼がしたこと。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "did", rename_all = "snake_case")]
pub enum PresetDone {
    Saved {
        name: String,
        /// コンプレッサーの鍵 (ほかのトラック) は入れなかった。
        key_left_out: bool,
        /// LFO が動かす先のうち、入れなかったものの数: チェーンの外のもの (音量・パン・センド)。デバイス 1 つのプリセットなら、その
        /// デバイスを動かすもの全部 (LFO は入らない)。ラックなら、入れた LFO の先のうち、ラックの外のもの。0 なら、項目ごと出ない。
        #[serde(default, skip_serializing_if = "is_zero")]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        lfo_targets_left_out: u32,
        /// 入れなかった、パッドのチェーンの名指しの数: 音源だけのプリセットなら全部 (ラックが入らない)。0 なら、項目ごと出ない。
        #[serde(default, skip_serializing_if = "is_zero")]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        pad_chains_left_out: u32,
    },
    Loaded {
        name: String,
        /// 保存したときに、入れなかった鍵がある。要るなら `device-set-key` で付ける。
        key_left_out: bool,
        /// 抜いたデバイスと一緒に、クリップから消えたエンベロープの数。Undo で戻る。0 なら、項目ごと出ない。
        #[serde(default, skip_serializing_if = "is_zero")]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        envelopes_removed: u32,
        /// 抜いたデバイスと一緒に消えた、LFO が動かす先の数。Undo で戻る。0 なら、項目ごと出ない。
        #[serde(default, skip_serializing_if = "is_zero")]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        lfo_targets_removed: u32,
    },
    Renamed {
        from: String,
        to: String,
    },
    Deleted {
        name: String,
        /// 使っていた音 (ライブラリの `sounds/` の中)。消さずに残してある。ほかに使うプリセットがあるものは入らず、1 つもなければ、項目ごと出ない。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<LeftSound>>", optional))]
        left_sounds: Vec<LeftSound>,
    },
    FolderSet,
}

/// プリセットを消したあとに残した音。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LeftSound {
    pub file: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub state: SoundUse,
}

/// 残した音が、まだ使われているか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SoundUse {
    /// どのプリセットも読めて、使うものがなかった。
    Unused,
    /// 読めないプリセットがあるので、使われているかは分からない。
    Unknown,
}
