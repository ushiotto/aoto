//! Undo / Redo の履歴。プロジェクトの写しではなく、「何がどう変わったか」([`Change`]) を持つ。
//!
//! # 変更 ([`Change`])
//!
//! 編集コマンドは、まず [`crate::Project::plan`] で「変更の並び」になり、それを [`Change::apply`] が適用する。
//! 取り消すときは、同じ並びを逆順に、逆向き ([`Direction::Back`]) で適用する。やり直すときは、もう一度前向きに適用する。
//! 最初の適用とやり直しが同じ関数を通るので、やり直した結果は最初の結果と 1 ビットも違わない
//! (作ったものの ID も、変更の中に入っている)。
//!
//! 変更は、適用する前に「いまの状態が、この変更の前提どおりか」を確かめる。合わなければ、何も変えずに断る
//! ([`CommandError::BrokenHistory`])。コマンドが作った履歴では起きない。ファイルから読んだ履歴は、
//! 開くときに端から端まで適用して確かめる ([`History::validate`])。
//!
//! # 履歴の位置 ([`Position`])
//!
//! 履歴の中の状態 1 つ 1 つに、別々の番号が付く。編集のたびに新しい番号ができ、Undo / Redo は前後の番号へ動く。
//! 「保存したときの位置」と「いまの位置」が同じなら、保存してから何も変わっていない。
//! revision からは決まらない (revision は Undo / Redo でも増える)。
//!
//! # 何も変えない編集
//!
//! 段に残すのは、前と後が (小数はビットまで) 違う変更だけ ([`Change::changes_nothing`])。1 つも残らない編集 (いまと同じ値の設定、
//! 0 拍の移動、行って戻ったバッチ) は、通るが、履歴に触らない: 段も、位置も、Redo も、そのまま。どのコマンドかは見ない。
//! 違う合言葉か、合言葉のないものなら、続いていたジェスチャーは終わる。
//!
//! ジェスチャーでまとめて、はじめの値に戻った段は、残る: 続きが、その段にまとまる。
//!
//! # 大きさの上限 ([`HISTORY_BYTE_BUDGET`])
//!
//! 編集のたびに、履歴の大きさ ([`History::bytes`]) が上限に収まるまで、いちばん古い変更から捨てる。
//! 直前の編集 1 つは、それだけで上限を超えていても残す (いま行った編集は必ず取り消せる)。
//!
//! まとめて実行した段が同じものに 2 度触ったら、段が持つのは前と後の違いだけ ([`crate::difference`])。だから 1 段の大きさは、
//! コマンドの数ではなく、前と後にあるものの数と中身で決まる。
//!
//! # ジェスチャー
//!
//! つまみを動かしているあいだの細かい編集は、呼ぶ側が同じ合言葉 (gesture) を付けて送る。
//! 直前の段が同じ合言葉で作られていて、次の条件をすべて満たすときだけ、新しい段を作らずに 1 つにまとめる
//! (Undo 1 回で、動かす前に戻る)。
//!
//! - 直前の段も今回の編集も、変更が **ちょうど 1 つ** で、どちらも値の書き換え
//!   (テンポ、トラックの名前、デバイスのパラメータ、バイパス、ストリップとマスターの値、出力の先、センドの値、クリップの長さ、ノートの値、曲の配置の場所)。
//! - 2 つの変更の宛先 (どのトラック・デバイス・クリップ・ノートか) が同じ。
//! - 2 つの変更が書き換えた **パラメータが同じ**。デバイスのパラメータは、変更そのものが名前
//!   ([`crate::ParamId`]) を持つ: 同じデバイスでも Cutoff と Resonance は別。ノートは位置 (高さ・開始) と長さと強さが別
//!   ([`Change::touched`]。値を変えなかったノートの変更は、どれとも合う)。
//! - 直前の変更の「あとの値」と、今回の変更の「まえの値」が、ビットまで同じ。
//!
//! まとめた段は「まえの値は直前の変更のもの、あとの値は今回の変更のもの」の変更 1 つになる ([`Change::followed_by`])。
//! 変更が 1 つで宛先もパラメータも同じなので、これは「直前の段のあとに今回の編集を適用したもの」とちょうど同じ働きをする。
//!
//! 変更が 2 つ以上あるバッチがまとまるのは、1 つの場合だけ: 直前の段も今回のバッチも、**互いに違うつまみ** ([`Dial`]:
//! デバイスのパラメータ、ストリップ、センドの量、マスター) の書き換えだけで、直前の段のつまみが、今回のバッチにすべて入っているとき
//! (EQ のハンドルは、周波数とゲインを一緒に変える。MIDI のつまみを 2 つ同時に回すと、2 つを 1 つのバッチで送る。途中で 1 つ増えても
//! よい)。つまみごとに、上の決まりでまとめる。違うつまみの書き換えは順番によらないので、まとめても働きは変わらない。
//!
//! それ以外 (ほかの変更が 2 つ以上あるバッチ、足す・消す・入れ替える編集、はみ出すノートを消すクリップの長さの変更、
//! 別のパラメータ) は、まとめずに新しい段にする: まとめないのは、いつでも安全。
//! 合言葉は続いたままなので、そのあとの同じパラメータの編集は、新しい段にまとまる。
//!
//! ジェスチャーは、合言葉のない編集か、別の合言葉の編集か、Undo / Redo で終わる。再生のコマンドでは終わらない。
//! アプリの「保存」は、保存した状態の上にあとの編集をまとめないよう、自分で終える ([`crate::Session::end_gesture_with`])。
//! 続いているジェスチャーの合言葉は、ファイルにも入る: ファイルを 1 コマンドずつ編集する CLI は、
//! 起動のたびに別のプロセスになるが、同じ合言葉を付ければ、起動中のアプリと同じようにまとまる (そういう決まり)。
//!
//! # つまみの動きを書いた線 ([`Grouping::Since`])
//!
//! つまみの動きを書いた線は、触り始めた位置からあとの、**そのつまみの**書き換えと合わせて、1 段にする: 1 度触ったことは、合言葉が
//! あってもなくても、あいだにほかの手やだれかの線の書き換えがはさまっていても、Undo 1 回で、値も線も触る前に戻る。はさまっていた
//! ものは、自分の段のまま、その前に残る (値の書き換えと、ほかのつまみや線の書き換えは、どちらを先にしても同じ結果になる)。
//!
//! マクロで回したつまみなら、マクロの位置 ([`Change::MacroValue`]) も一緒に集める ([`crate::Session::draw`])。ラックの表を変えた段
//! ([`Change::Racks`]) があれば、値も位置も、そこまで: 表は、そのときの位置ごと覚えているので、位置だけを越えさせると、Undo が古い位置を戻す。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::assets::{asset_uses, check_asset_count, check_unused, Asset, AssetSource};
use crate::audio_clip::AudioClip;
use crate::command::CommandError;
use crate::devices::{check_place, check_room, ChainError, Device, DeviceKind, DeviceSettings};
use crate::envelope::{
    check_envelopes, check_song_lines, check_targets, line_to, put_line, Automated, Envelope,
    EnvelopeError,
};
use crate::ids::{
    AssetId, ClipId, DeviceId, Host, LineHome, MacroId, PadId, Raw, SceneId, TrackId, MAX_COUNTER,
};
use crate::launch::{ClipLaunchSettings, LaunchSettings};
use crate::lfo::{check_lfos, Lfo};
use crate::macros::{Macro, MacroTarget};
use crate::mapping::{check_mapping_count, Mapping};
use crate::mixer::{Master, MixParam, Monitor, Switch};
use crate::pads::{check_pad_chains, check_pads, replaced, Pad};
use crate::parameters::{ParamError, ParamId, ParamValue};
use crate::points::PointsEdit;
use crate::project::{
    check_clip, check_clip_length, check_devices, check_follows, check_note, check_note_count,
    check_tempo, check_track_count, Clip, ClipContent, Note, Project, SameBits, Scene, Track,
};
use crate::racks::{self, check_racks, Rack, RackChain};
use crate::routing::{TrackRole, TrackSend};
use crate::scene_follow::SceneFollow;
use crate::song::{
    check_placement_count, check_song, move_in_song, put_song, ClipAt, Moved, Placement,
};
use crate::transport::TransportSettings;

/// 履歴 (Undo と Redo を合わせたもの) の大きさの上限 (バイト)。[`History::bytes`] で数える。
///
/// 16 MiB。ノート 1 つの編集は 100 バイトほどなので、ふつうの編集なら 10 万回ぶんを超える。
/// 4096 ノートのクリップを丸ごと消す編集 (130 KiB ほど) でも、100 回ぶんは残る。
pub const HISTORY_BYTE_BUDGET: usize = 16 * 1024 * 1024;

/// ジェスチャーの合言葉の長さの上限 (バイト)。
pub const MAX_GESTURE_BYTES: usize = 64;

/// 履歴の中の、状態 1 つの番号。同じ番号なら、同じ状態 (同じプロジェクトの中身)。
///
/// 編集のたびに新しい番号ができる。Undo / Redo は、前後の番号へ動く。保存される。
/// 外からは、大小に意味はない (比べられるのは、同じかどうかだけ)。履歴の中では、あとの段ほど大きい。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Position(u64);

/// 変更を適用する向き。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    /// 最初の適用と、やり直し (Redo)。
    Forward,
    /// 取り消し (Undo)。
    Back,
}

impl Direction {
    /// (適用する前の値, 適用したあとの値)。
    pub(crate) fn pick<'a, T: ?Sized>(self, before: &'a T, after: &'a T) -> (&'a T, &'a T) {
        match self {
            Self::Forward => (before, after),
            Self::Back => (after, before),
        }
    }
}

/// プロジェクトへの変更 1 つ。逆向きにも適用できるだけの中身を持つ。
///
/// `track` / `device` / `scene` / `note` は 1 始まりの番号で、その変更を適用する時点の並びでの位置。
/// 足す変更では「足したあとの位置」、消す変更では「消す前の位置」。
/// `track_id` / `device_id` は ID で、並びが変わっても同じものを指す。
/// デバイスの変更の `track` / `track_id` は、チェーンの持ち主 ([`Host`]): トラックか、マスター。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Change {
    Tempo {
        before: f64,
        after: f64,
    },
    /// トランスポートの設定 (拍子、ループ、パンチ、メトロノーム) の書き換え。設定を丸ごと、前とあとで持つ。
    Transport {
        before: TransportSettings,
        after: TransportSettings,
    },
    /// 起動の設定 (クオンタイズ、空きスロット) の書き換え。設定を丸ごと、前とあとで持つ。
    Launch {
        before: LaunchSettings,
        after: LaunchSettings,
    },
    TrackAdded {
        track: usize,
        value: Box<Track>,
    },
    TrackRemoved {
        track: usize,
        value: Box<Track>,
    },
    /// トラックを、位置 `from` から位置 `to` へ動かす。中身も、指し方も変わらない。
    TrackMoved {
        from: usize,
        to: usize,
    },
    TrackName {
        track: usize,
        before: String,
        after: String,
    },
    /// チェーンにデバイスを挿す。`device` は、挿したあとの位置。
    DeviceAdded {
        track: Host<usize>,
        device: usize,
        value: Box<Device>,
    },
    /// チェーンからデバイスを抜く。`device` は、抜く前の位置。
    DeviceRemoved {
        track: Host<usize>,
        device: usize,
        value: Box<Device>,
    },
    /// チェーンの中でデバイスを `from` から `to` へ動かす (どちらも、そのデバイスの位置)。
    DeviceMoved {
        track: Host<usize>,
        from: usize,
        to: usize,
    },
    /// デバイスのバイパスの書き換え。宛先は、位置ではなく ID ([`Change::Param`] と同じ)。
    DeviceBypass {
        track_id: Host<TrackId>,
        device_id: DeviceId,
        before: bool,
        after: bool,
    },
    /// デバイスのパラメータ 1 つの書き換え。宛先は、トラックの ID とデバイスの ID と、パラメータの名前。
    /// 位置ではない: デバイスを並べ替えても、同じデバイスを指す。その ID のデバイスが、その ID のトラックになければ、断る。
    Param {
        track_id: Host<TrackId>,
        device_id: DeviceId,
        param: ParamId,
        before: ParamValue,
        after: ParamValue,
    },
    /// サンプラーのサンプルの書き換え。宛先は、[`Change::Param`] と同じ。
    Sample {
        track_id: Host<TrackId>,
        device_id: DeviceId,
        before: Option<AssetId>,
        after: Option<AssetId>,
    },
    /// ドラムのパッド 1 枚を、足す (`before` がない)・消す (`after` がない)・書き換える (名前、ノートと強さ、音。ID は変わらない)。
    /// 並びの中の位置は、ノートと強さで決まる。
    Pad {
        track_id: TrackId,
        before: Option<Box<Pad>>,
        after: Option<Box<Pad>>,
    },
    /// ドラムのパッドのパラメータ 1 つの書き換え。[`Change::Pad`] と分けるのは、続けて動かした値がまとまるように、[`Change::Param`] と同じ形で。
    PadParam {
        track_id: TrackId,
        pad_id: PadId,
        param: ParamId,
        before: ParamValue,
        after: ParamValue,
    },
    /// コンプレッサーの鍵 (`None` なら、自分に入ってくる音) の書き換え。宛先は、[`Change::Param`] と同じ。
    Key {
        track_id: Host<TrackId>,
        device_id: DeviceId,
        before: Option<TrackId>,
        after: Option<TrackId>,
    },
    /// ラックの表 ([`crate::racks`]) の書き換え。持ち主の表を丸ごと、前とあとで持つ。
    ///
    /// デバイスの変更と並ぶ段では、途中で並びと表が食い違う。合っているかは、段の終わりに見る ([`Reshaped`])。
    Racks {
        track_id: Host<TrackId>,
        before: Vec<Rack>,
        after: Vec<Rack>,
    },
    /// マクロの位置の書き換え。先の値は、同じ段の [`Change::Param`]。
    ///
    /// 表 ([`Change::Racks`]) ごと持たない: つまみの動きを書いた線は、位置を、ほかの段を越えて集める ([`History::gathered`])。
    MacroValue {
        track_id: Host<TrackId>,
        macro_id: MacroId,
        before: f32,
        after: f32,
    },
    /// 出力の先 (グループ。`None` ならマスター) の書き換え。
    Output {
        track_id: TrackId,
        before: Option<TrackId>,
        after: Option<TrackId>,
    },
    /// リターン `to` へのセンド 1 つの書き換え。`None` は、センドがないこと。
    Send {
        track_id: TrackId,
        to: TrackId,
        before: Option<TrackSend>,
        after: Option<TrackSend>,
    },
    /// ストリップの数の値 1 つの書き換え。宛先は、トラックの ID と値の名前。
    StripValue {
        track_id: TrackId,
        param: MixParam,
        before: f32,
        after: f32,
    },
    /// ストリップの切り替え (ミュート・ソロ・アーム) 1 つの書き換え。
    StripSwitch {
        track_id: TrackId,
        switch: Switch,
        before: bool,
        after: bool,
    },
    /// 入力の音を聞くか、の書き換え。
    StripMonitor {
        track_id: TrackId,
        before: Monitor,
        after: Monitor,
    },
    /// マスターの音量。
    MasterVolume {
        before: f32,
        after: f32,
    },
    /// シーンを足す。どのトラックにも、その位置に空のスロットが入る。
    SceneAdded {
        scene: usize,
        value: Scene,
    },
    /// シーンを消す。その位置のスロットは、どのトラックでも空でなければならない。
    SceneRemoved {
        scene: usize,
        value: Scene,
    },
    /// シーンの名前。
    SceneName {
        scene_id: SceneId,
        before: String,
        after: String,
    },
    /// シーンのフォローアクション。
    SceneFollow {
        scene_id: SceneId,
        before: Option<SceneFollow>,
        after: Option<SceneFollow>,
    },
    /// シーンを、その行のスロットごと、位置 `from` から位置 `to` へ動かす。
    SceneMoved {
        from: usize,
        to: usize,
    },
    /// スロットの中身を、丸ごと入れ替える (クリップを置く・消す・置き換える・ノートをすべて消す)。
    /// クリップの移動は、もとのスロットを空にする変更と、移った先に置く変更の 2 つ。
    Slot {
        track: usize,
        scene: usize,
        before: Option<Box<Clip>>,
        after: Option<Box<Clip>>,
    },
    /// 曲の配置の入れ替え: 消えるものと、現れるもの (どちらも始まりの順)。変わらない配置は入れない。並びの中の位置は、始まりで決まる。
    /// 内容だけの書き換えは、この変更ではなく、下の `at` がクリップの ID を指す変更になる。
    Song {
        track_id: TrackId,
        removed: Vec<Placement>,
        added: Vec<Placement>,
    },
    /// 曲の配置の場所の書き換え。中身は変わらないので、入れない。いくつあっても、どれも外してから置く: 入れ替わるものどうしも、
    /// 途中で重ならない。
    SongMoved {
        moved: Vec<Moved>,
    },
    /// クリップの長さ。短くするときは、はみ出すノートを先に `NoteRemoved` で消しておく。
    ClipLength {
        track: usize,
        #[serde(flatten)]
        at: ClipAt,
        before: f64,
        after: f64,
    },
    /// オーディオクリップの、アセットのほかの中身の書き換え。中身を丸ごと、前とあとで持つ。
    ClipAudio {
        track: usize,
        #[serde(flatten)]
        at: ClipAt,
        before: Box<AudioClip>,
        after: Box<AudioClip>,
    },
    /// クリップの起動の設定の書き換え。設定を丸ごと、前とあとで持つ。
    ClipLaunch {
        track: usize,
        scene: usize,
        before: ClipLaunchSettings,
        after: ClipLaunchSettings,
    },
    /// クリップのエンベロープ 1 つの書き換え。`None` は、エンベロープがないこと。宛先は、位置ではなくクリップの ID。
    Envelope {
        clip_id: ClipId,
        target: Automated,
        before: Option<Envelope>,
        after: Option<Envelope>,
    },
    /// 曲の時間の線 ([`Track::lines`]、[`crate::Master::lines`]) 1 つの書き換え。長くなるので、違う点だけを持つ。線を作る・消すのも、これ。
    SongLine {
        track_id: Host<TrackId>,
        target: Automated,
        edit: PointsEdit,
    },
    NoteAdded {
        track: usize,
        #[serde(flatten)]
        at: ClipAt,
        note: usize,
        value: Note,
    },
    NoteRemoved {
        track: usize,
        #[serde(flatten)]
        at: ClipAt,
        note: usize,
        value: Note,
    },
    /// ノートの値 (高さ・位置・長さ・強さ) の書き換え。ID は変わらない。
    Note {
        track: usize,
        #[serde(flatten)]
        at: ClipAt,
        note: usize,
        before: Note,
        after: Note,
    },
    /// アセットへの参照を足す。ファイルは、もう写し終えてある (履歴が持つのは参照だけ)。
    AssetAdded {
        asset: usize,
        value: Box<Asset>,
    },
    /// アセットへの参照を消す。ファイルは消さない (取り消せば、また使う)。
    AssetRemoved {
        asset: usize,
        value: Box<Asset>,
    },
    /// アセットの中身の差し替え。宛先は ID。
    AssetReplaced {
        asset_id: AssetId,
        before: Box<AssetSource>,
        after: Box<AssetSource>,
    },
    /// MIDI の割り当てを足す。
    MappingAdded {
        mapping: usize,
        value: Box<Mapping>,
    },
    /// MIDI の割り当てを消す。指す先を消す編集では、先を消す変更より前に並ぶ。
    MappingRemoved {
        mapping: usize,
        value: Box<Mapping>,
    },
    /// トラックの LFO 1 つ (並びの `lfo` 番め、1 始まり): 足す (`before` がない)・消す (`after` がない)・書き換える (ID は変わらない)。
    Lfo {
        track_id: TrackId,
        lfo: usize,
        before: Option<Box<Lfo>>,
        after: Option<Box<Lfo>>,
    },
    /// MIDI の割り当ての、出どころか範囲の書き換え。ID と先は変わらない。
    MappingChanged {
        mapping: usize,
        before: Box<Mapping>,
        after: Box<Mapping>,
    },
}

pub(crate) fn broken(what: impl Into<String>) -> CommandError {
    CommandError::BrokenHistory(what.into())
}

/// 1 始まりの番号を、`len` 個の並びの位置 (0 始まり) にする。
fn position(number: usize, len: usize, what: &str) -> Result<usize, CommandError> {
    number
        .checked_sub(1)
        .filter(|index| *index < len)
        .ok_or_else(|| broken(format!("there is no {what} {number}")))
}

/// 1 始まりの番号を、`len` 個の並びに 1 つ足すときの位置 (0 始まり) にする。末尾の次まで。
fn insertion(number: usize, len: usize, what: &str) -> Result<usize, CommandError> {
    number
        .checked_sub(1)
        .filter(|index| *index <= len)
        .ok_or_else(|| {
            broken(format!(
                "{what} {number} cannot be added: there are only {len}"
            ))
        })
}

fn track_at(project: &mut Project, track: usize) -> Result<&mut Track, CommandError> {
    let index = position(track, project.tracks.len(), "track")?;
    project
        .tracks
        .get_mut(index)
        .ok_or_else(|| broken(format!("there is no track {track}")))
}

pub(crate) fn track_by_id(
    project: &mut Project,
    track_id: TrackId,
) -> Result<&mut Track, CommandError> {
    let mut tracks = project.tracks.iter_mut();
    tracks
        .find(|track| track.id == track_id)
        .ok_or_else(|| broken(format!("there is no track {track_id}")))
}

fn slot_at(
    project: &mut Project,
    track: usize,
    scene: usize,
) -> Result<&mut Option<Clip>, CommandError> {
    let scene_index = position(scene, project.scenes.len(), "scene")?;
    track_at(project, track)?
        .clips
        .get_mut(scene_index)
        .ok_or_else(|| broken(format!("track {track} has no slot {scene}")))
}

fn clip_at<'a>(
    project: &'a mut Project,
    places: &mut Places,
    track: usize,
    at: ClipAt,
) -> Result<&'a mut Clip, CommandError> {
    let missing = || broken(format!("there is no clip at track {track} / {at}"));
    let found = match at {
        ClipAt::Scene(scene) => slot_at(project, track, scene)?.as_mut(),
        ClipAt::Clip(id) => {
            let (own, place) = places.of(project, id).ok_or_else(missing)?;
            let index = position(track, project.tracks.len(), "track")?;
            let track = track_at(project, track)?;
            // 曲の上のものだけ。スロットのクリップは、シーンで指す。
            let here = own == index && place >= track.clips.len();
            here.then(|| placed_clip(track, place)).flatten()
        }
    };
    found.ok_or_else(missing)
}

fn insert_track(project: &mut Project, track: usize, value: &Track) -> Result<(), CommandError> {
    let index = insertion(track, project.tracks.len(), "track")?;
    check_track_count(project.tracks.len() + 1)?;
    value.check_role(project.scenes.len()).map_err(broken)?;
    check_devices(value)?;
    check_pads(value.role.has_instrument(), &value.pads)?;
    check_pad_chains(&value.racks, &value.pads)?;
    value.strip.check()?;
    for clip in value.clips.iter().flatten() {
        check_clip(clip)?;
    }
    check_song(value)
        .map_err(|(number, problem)| broken(format!("placement {number}: {problem}")))?;
    check_placement_count(project.placements() + value.song.len())?;
    check_track_follows(value)?;
    check_track_targets(value)?;
    let samples = value.devices.iter().filter_map(|own| own.settings.sample());
    let pads = value.pads.iter().filter_map(|own| own.sample);
    for sample in samples.chain(pads) {
        check_asset_exists(project, sample)?;
    }
    for clip in value.every_clip() {
        check_clip_asset(project, clip)?;
    }
    project.tracks.insert(index, value.clone());
    let remove = |project: &mut Project| {
        project.tracks.remove(index);
    };
    keep_histories(project, remove)?;
    keep_routed(project, remove)
}

/// トラック `track_id` のパッド 1 枚を `from` から `to` にする (`None` なら、ない)。
fn put_pad(
    project: &mut Project,
    track_id: TrackId,
    from: Option<&Pad>,
    to: Option<&Pad>,
) -> Result<(), CommandError> {
    if let Some(asset) = to.and_then(|own| own.sample) {
        check_asset_exists(project, asset)?;
    }
    let track = track_by_id(project, track_id)?;
    let kept = from.zip(to).is_none_or(|(from, to)| from.id == to.id);
    let pads = replaced(&track.pads, from, to).filter(|_| kept);
    let pads = pads.ok_or_else(|| {
        broken(format!(
            "a pad of track {track_id} is not the one that was recorded"
        ))
    })?;
    check_pads(track.role.has_instrument(), &pads)?;
    track.pads = pads;
    Ok(())
}

/// `clip` が鳴らすアセットが、表にあるか。
pub(crate) fn check_clip_asset(project: &Project, clip: &Clip) -> Result<(), CommandError> {
    let audio = clip.audio();
    audio.map_or(Ok(()), |audio| check_asset_exists(project, audio.asset))
}

/// サンプラーかクリップが指すアセットが、表にあるか。
fn check_asset_exists(project: &Project, asset: AssetId) -> Result<(), CommandError> {
    let known = project.assets.iter().any(|known| known.id == asset);
    known
        .then_some(())
        .ok_or_else(|| broken(format!("there is no asset {asset}")))
}

/// 変更を当てたあとの (か、これから入れる) `track` のエンベロープと LFO の先が、どれもそのトラックにあるか。
fn check_track_targets(track: &Track) -> Result<(), CommandError> {
    check_targets(track).map_err(|(spot, problem)| broken(format!("{spot}: {problem}")))?;
    check_song_lines(track).map_err(|problem| broken(format!("along the song: {problem}")))?;
    check_lfos(track).map_err(|(lfo, problem)| broken(format!("LFO {lfo}: {problem}")))
}

/// 変更を当てたあとのマスターの曲の線の先が、どれもマスターにあるか。
fn check_master_targets(master: &Master) -> Result<(), CommandError> {
    let checked = master.check_lines();
    checked.map_err(|problem| broken(format!("the master along the song: {problem}")))
}

/// `track_id` の、`target` を動かす曲の線を `before` から `after` にする変更。
pub(crate) fn line_change(
    track_id: Host<TrackId>,
    target: Automated,
    before: Option<&Envelope>,
    after: Option<&Envelope>,
) -> Change {
    let before = before.map_or(&[][..], |own| own.points.as_slice());
    let after = after.map_or(&[][..], |own| own.points.as_slice());
    Change::SongLine {
        track_id,
        target,
        edit: PointsEdit::new(before, after),
    }
}

/// `host` の、`target` を動かす曲の線に、`edit` を当てる。
fn put_song_line(
    project: &mut Project,
    (host, target): (Host<TrackId>, Automated),
    edit: &PointsEdit,
    direction: Direction,
) -> Result<(), CommandError> {
    let known = project.stored(host, target).is_some();
    let lines = match host {
        Host::Master => &mut project.master.lines,
        Host::Track(track_id) => &mut track_by_id(project, track_id)?.lines,
    };
    if !known {
        return Err(broken(EnvelopeError::NoSuchTarget { target }.to_string()));
    }
    let before = line_to(lines, target).map(|own| Arc::clone(&own.points));
    let before = before.unwrap_or_default();
    let after = edit.applied(&before, direction).ok_or_else(|| {
        broken(format!(
            "the envelope of {} for {target} along the song is not the one that was recorded",
            host.named()
        ))
    })?;
    let line = (!after.is_empty()).then(|| Envelope {
        target,
        points: Arc::new(after),
    });
    let own = lines.clone();
    put_line(lines, target, line);
    let checked = check_envelopes(LineHome::Song, lines);
    if checked.is_err() {
        *lines = own;
    }
    checked
}

/// トラック `track_id` の `lfo` 番め (1 始まり) の LFO を `from` から `to` にする (`None` なら、ない)。
fn put_lfo(
    project: &mut Project,
    (track_id, lfo): (TrackId, usize),
    from: Option<&Lfo>,
    to: Option<&Lfo>,
) -> Result<(), CommandError> {
    let track = track_by_id(project, track_id)?;
    let index = match from {
        Some(_) => position(lfo, track.lfos.len(), "LFO")?,
        None => insertion(lfo, track.lfos.len(), "LFO")?,
    };
    let kept = from.zip(to).is_none_or(|(from, to)| from.id == to.id);
    if !kept || from.is_some_and(|from| track.lfos.get(index) != Some(from)) {
        return Err(broken(format!(
            "LFO {lfo} of track {track_id} is not the one that was recorded"
        )));
    }
    let before = track.lfos.clone();
    let taken = index..index + usize::from(from.is_some());
    track.lfos.splice(taken, to.cloned());
    let checked = check_track_targets(track);
    if checked.is_err() {
        track.lfos = before;
    }
    checked
}

/// クリップのある場所: トラックの位置と、[`Track::every_clip`] の順の位置 (どちらも 0 始まり)。
type Place = (usize, usize);

/// クリップの ID から、その場所。続けて当てる変更で、1 つごとに全部のクリップを探さないために、覚えておく。
///
/// 1 度めは探すだけで、2 度めに表を作る: 1 つだけの編集は、何も作らない。クリップの場所を変える変更のあとは、忘れる
/// ([`Change::moves_clips`])。忘れ損ねても、間違ったクリップは返さない: 表の場所にいるクリップの ID を確かめ、違えば探す。
#[derive(Debug, Default)]
pub(crate) enum Places {
    #[default]
    New,
    Asked,
    Known(BTreeMap<ClipId, Place>),
}

/// すべてのクリップと、その場所。
fn places_of(project: &Project) -> impl Iterator<Item = (ClipId, Place)> + '_ {
    let tracks = project.tracks.iter().enumerate();
    tracks.flat_map(|(track, own)| {
        let slots = own.clips.iter().enumerate();
        let slots = slots.filter_map(|(at, slot)| Some((at, slot.as_ref()?)));
        let song = (own.clips.len()..).zip(own.song.iter().map(|own| &own.clip));
        let clips = slots.chain(song);
        clips.map(move |(at, clip)| (clip.id, (track, at)))
    })
}

impl Places {
    fn of(&mut self, project: &mut Project, clip: ClipId) -> Option<Place> {
        *self = match std::mem::take(self) {
            Self::New => Self::Asked,
            Self::Asked => Self::Known(places_of(project).collect()),
            known @ Self::Known(_) => known,
        };
        if let Self::Known(places) = self {
            if let Some((track, at)) = places.get(&clip).copied() {
                let own = project.tracks.get_mut(track);
                let own = own.and_then(|own| placed_clip(own, at));
                if own.is_some_and(|own| own.id == clip) {
                    return Some((track, at));
                }
            }
        }
        let mut all = places_of(project);
        all.find(|(id, _)| *id == clip).map(|(_, place)| place)
    }
}

/// [`Places`] の場所にあるクリップ。
fn placed_clip(track: &mut Track, at: usize) -> Option<&mut Clip> {
    match at.checked_sub(track.clips.len()) {
        None => track.clips.get_mut(at)?.as_mut(),
        Some(at) => track.song.get_mut(at).map(|own| &mut own.clip),
    }
}

fn put_envelope(
    project: &mut Project,
    places: &mut Places,
    (clip_id, target): (ClipId, Automated),
    from: Option<&Envelope>,
    to: Option<&Envelope>,
) -> Result<(), CommandError> {
    let missing = || broken(format!("there is no clip {clip_id}"));
    let (track, at) = places.of(project, clip_id).ok_or_else(missing)?;
    let track = project.tracks.get_mut(track).ok_or_else(missing)?;
    // 新しく指すようになるのは、入れる線の先だけ。ほかのクリップは変わらないので、見直さない。
    if to.is_some_and(|own| track.stored(own.target).is_none()) {
        return Err(broken(EnvelopeError::NoSuchTarget { target }.to_string()));
    }
    let clip = placed_clip(track, at).ok_or_else(missing)?;
    let of = |own: Option<&Envelope>| own.is_none_or(|own| own.target == target);
    if clip.envelope(target) != from || !of(from) || !of(to) {
        return Err(broken(format!(
            "the envelope of clip {clip_id} for {target} is not the one that was recorded"
        )));
    }
    let before = clip.envelopes.clone();
    clip.put_envelope(target, to.cloned());
    let checked = check_envelopes(LineHome::Clip(()), &clip.envelopes);
    if checked.is_err() {
        clip.envelopes = before;
    }
    checked
}

/// 変更を当てたあとの (か、これから入れる) `track` のフォローアクションが、そのトラックにあるクリップだけを名指ししているか。
fn check_track_follows(track: &Track) -> Result<(), CommandError> {
    check_follows(track).map_err(|(scene, problem)| broken(format!("scene {scene}: {problem}")))
}

fn remove_track(project: &mut Project, track: usize, value: &Track) -> Result<(), CommandError> {
    let index = position(track, project.tracks.len(), "track")?;
    if project.tracks.get(index) != Some(value) {
        return Err(broken(format!(
            "track {track} is not the one that was recorded"
        )));
    }
    let removed = project.tracks.remove(index);
    let back = removed.clone();
    keep_mapped(project, |project| project.tracks.insert(index, back))?;
    keep_routed(project, |project| project.tracks.insert(index, removed))
}

/// 適用し終えた変更のあと、MIDI の割り当てが、どれもまだあるものを指しているかを確かめる。だめなら `revert` で戻して断る。
fn keep_mapped(
    project: &mut Project,
    revert: impl FnOnce(&mut Project),
) -> Result<(), CommandError> {
    let checked = project.check_mappings();
    checked.map_err(|(mapping, error)| {
        revert(project);
        broken(format!("MIDI mapping {mapping}: {error}"))
    })
}

fn insert_mapping(
    project: &mut Project,
    mapping: usize,
    value: &Mapping,
) -> Result<(), CommandError> {
    let index = insertion(mapping, project.mappings.len(), "MIDI mapping")?;
    check_mapping_count(project.mappings.len() + 1)?;
    project.check_mapping(value)?;
    project.mappings.insert(index, value.clone());
    Ok(())
}

/// 位置 `mapping` の割り当て。`value` (記録したもの) と違えば断る。
fn mapping_at<'a>(
    project: &'a mut Project,
    mapping: usize,
    value: &Mapping,
) -> Result<(usize, &'a mut Mapping), CommandError> {
    let index = position(mapping, project.mappings.len(), "MIDI mapping")?;
    let found = project.mappings.get_mut(index);
    found
        .filter(|found| **found == *value)
        .map(|found| (index, found))
        .ok_or_else(|| {
            broken(format!(
                "MIDI mapping {mapping} is not the one that was recorded"
            ))
        })
}

/// 適用し終えた変更のあと、音の行き先が決まりどおりかを確かめる。だめなら `revert` で戻して断る。
fn keep_routed(
    project: &mut Project,
    revert: impl FnOnce(&mut Project),
) -> Result<(), CommandError> {
    let checked = project.check_routing();
    checked.map_err(|(_, error)| {
        revert(project);
        error.into()
    })
}

/// 適用し終えた変更のあと、長い履歴を持つデバイスが多すぎないかを確かめる。だめなら `revert` で戻して断る。
fn keep_histories(
    project: &mut Project,
    revert: impl FnOnce(&mut Project),
) -> Result<(), CommandError> {
    let checked = project.check_histories();
    checked.map_err(|(_, error)| {
        revert(project);
        error.into()
    })
}

/// センドを、宛先の ID の順のまま入れ替える。
fn put_send(sends: &mut Vec<TrackSend>, to: TrackId, send: Option<TrackSend>) {
    sends.retain(|own| own.to != to);
    if let Some(send) = send {
        let at = sends.partition_point(|own| own.to < send.to);
        sends.insert(at, send);
    }
}

/// `host` のチェーンと、その最初のエフェクトの位置 (0 始まり)。
fn chain_at(
    project: &mut Project,
    host: Host<usize>,
) -> Result<(bool, &mut Vec<Device>), CommandError> {
    let Host::Track(track) = host else {
        return Ok((false, &mut project.master.devices));
    };
    let track = track_at(project, track)?;
    Ok((track.role.has_instrument(), &mut track.devices))
}

/// エフェクト (音源ではないデバイス) の、チェーンの中の位置 (0 始まり)。音源の位置 (1) は断る。
fn effect_at(chain: &[Device], host: Host<usize>, device: usize) -> Result<usize, CommandError> {
    let index = position(device, chain.len(), &format!("device of {},", host.named()))?;
    if chain.get(index).map(Device::kind) == Some(DeviceKind::Instrument) {
        return Err(ChainError::InstrumentIsFixed.into());
    }
    Ok(index)
}

fn insert_device(
    project: &mut Project,
    host: Host<usize>,
    device: usize,
    value: &Device,
) -> Result<(), CommandError> {
    let (plays, chain) = chain_at(project, host)?;
    let index = insertion(device, chain.len(), "device")?;
    check_place(plays, chain, value.kind(), device)?;
    check_room(chain)?;
    value.settings.check()?;
    chain.insert(index, *value);
    let remove = |project: &mut Project| {
        if let Ok((_, chain)) = chain_at(project, host) {
            chain.remove(index);
        }
    };
    keep_histories(project, remove)?;
    if value.settings.key().is_none() {
        return Ok(());
    }
    keep_routed(project, remove)
}

fn remove_device(
    project: &mut Project,
    host: Host<usize>,
    device: usize,
    value: &Device,
) -> Result<(), CommandError> {
    let (_, chain) = chain_at(project, host)?;
    let index = effect_at(chain, host, device)?;
    if chain.get(index) != Some(value) {
        return Err(broken(format!(
            "device {device} of {} is not the one that was recorded",
            host.named()
        )));
    }
    chain.remove(index);
    let revert = |project: &mut Project| {
        if let Ok((_, chain)) = chain_at(project, host) {
            chain.insert(index, *value);
        }
    };
    let checked = match host {
        Host::Master => check_master_targets(&project.master),
        Host::Track(track) => check_track_targets(track_at(project, track)?),
    };
    if let Err(error) = checked {
        revert(project);
        return Err(error);
    }
    keep_mapped(project, revert)
}

/// チェーンの中のデバイスを、位置 `from` から位置 `to` へ動かす。
fn move_device(
    project: &mut Project,
    host: Host<usize>,
    from: usize,
    to: usize,
) -> Result<(), CommandError> {
    let (plays, chain) = chain_at(project, host)?;
    let from = effect_at(chain, host, from)?;
    let index = position(to, chain.len(), &format!("device of {},", host.named()))?;
    let moved = chain.remove(from);
    if let Err(error) = check_place(plays, chain, moved.kind(), to) {
        chain.insert(from, moved);
        return Err(error.into());
    }
    chain.insert(index, moved);
    Ok(())
}

/// `host` のチェーンの、ID が `device_id` のデバイス。
fn device_by_id(
    project: &mut Project,
    host: Host<TrackId>,
    device_id: DeviceId,
) -> Result<&mut Device, CommandError> {
    let chain = match host {
        Host::Master => &mut project.master.devices,
        Host::Track(track_id) => &mut track_by_id(project, track_id)?.devices,
    };
    let mut chain = chain.iter_mut();
    chain
        .find(|device| device.id == device_id)
        .ok_or_else(|| broken(format!("{} has no device {device_id}", host.named())))
}

/// `host` のラックの表。
fn racks_by_id(project: &mut Project, host: Host<TrackId>) -> Result<&mut Vec<Rack>, CommandError> {
    Ok(match host {
        Host::Master => &mut project.master.racks,
        Host::Track(track_id) => &mut track_by_id(project, track_id)?.racks,
    })
}

/// 1 つの段の中で、デバイスの並び・鍵・ラックの表のどれかが変わった持ち主 (`None` はマスター)。
///
/// 並びと表を別々に変える段は、途中で食い違うので、段の終わりに 1 度だけ見る。変わった持ち主だけを見る: 履歴には何万段もありうる。
#[derive(Debug, Default)]
struct Reshaped(BTreeSet<Option<TrackId>>);

impl Reshaped {
    /// `project` に当て終えた `change` で、変わった持ち主。トラックごと現れるときは、そこで見てある ([`insert_track`])。
    fn note(&mut self, change: &Change, project: &Project) {
        let host = match change {
            Change::DeviceAdded { track, .. }
            | Change::DeviceRemoved { track, .. }
            | Change::DeviceMoved { track, .. } => match track.track() {
                None => None,
                Some(track) => {
                    let found = track.checked_sub(1).and_then(|at| project.tracks.get(at));
                    let Some(found) = found else { return };
                    Some(found.id)
                }
            },
            Change::Key { track_id, .. } | Change::Racks { track_id, .. } => track_id.track(),
            Change::Pad { track_id, .. } => Some(*track_id),
            _ => return,
        };
        self.0.insert(host);
    }

    /// 変わった持ち主の並びと表が、合っているか ([`check_racks`])。段の中で消えたトラックは、見ない。
    fn check(&self, project: &Project) -> Result<(), CommandError> {
        for host in &self.0 {
            let (host, devices, racks) = match host {
                None => (Host::Master, &project.master.devices, &project.master.racks),
                Some(id) => match project.tracks.iter().find(|own| own.id == *id) {
                    Some(own) => {
                        check_pad_chains(&own.racks, &own.pads)
                            .map_err(|error| broken(error.to_string()))?;
                        (Host::Track(*id), &own.devices, &own.racks)
                    }
                    None => continue,
                },
            };
            check_racks(devices, racks)
                .map_err(|error| broken(format!("{}: {error}", host.named())))?;
        }
        Ok(())
    }
}

/// スロットを持つトラック。
fn with_slots(project: &mut Project) -> impl Iterator<Item = &mut Track> {
    let tracks = project.tracks.iter_mut();
    tracks.filter(|track| track.role.has_clips())
}

fn insert_scene(project: &mut Project, scene: usize, value: &Scene) -> Result<(), CommandError> {
    let index = insertion(scene, project.scenes.len(), "scene")?;
    project.scenes.insert(index, value.clone());
    keep_followed(project, |project| {
        project.scenes.remove(index);
    })?;
    for track in with_slots(project) {
        track.clips.insert(index, None);
    }
    Ok(())
}

fn remove_scene(project: &mut Project, scene: usize, value: &Scene) -> Result<(), CommandError> {
    let index = position(scene, project.scenes.len(), "scene")?;
    if project.scenes.get(index) != Some(value) {
        return Err(broken(format!(
            "scene {scene} is not the one that was recorded"
        )));
    }
    let empty = |track: &Track| track.clips.get(index).is_some_and(Option::is_none);
    if !with_slots(project).all(|track| empty(track)) {
        return Err(broken(format!("scene {scene} still holds a clip")));
    }
    let removed = project.scenes.remove(index);
    keep_mapped(project, |project| {
        project.scenes.insert(index, removed.clone());
    })?;
    keep_followed(project, |project| project.scenes.insert(index, removed))?;
    for track in with_slots(project) {
        track.clips.remove(index);
    }
    Ok(())
}

/// シーンのフォローアクションを `from` から `to` にする。
fn refollow(
    project: &mut Project,
    scene_id: SceneId,
    from: Option<SceneFollow>,
    to: Option<SceneFollow>,
) -> Result<(), CommandError> {
    let find = |project: &Project| project.scenes.iter().position(|own| own.id == scene_id);
    let index = find(project).ok_or_else(|| broken(format!("there is no scene {scene_id}")))?;
    let set = |project: &mut Project, follow| {
        if let Some(own) = project.scenes.get_mut(index) {
            own.follow = follow;
        }
    };
    if project.scenes.get(index).map(|own| own.follow) != Some(from) {
        return Err(broken(format!(
            "the follow action of scene {scene_id} is not the one that was recorded"
        )));
    }
    set(project, to);
    keep_followed(project, |project| set(project, from))
}

/// シーンのフォローアクションが、いないシーンを名指しするようになったら、`undo` で戻して断る。
fn keep_followed(
    project: &mut Project,
    undo: impl FnOnce(&mut Project),
) -> Result<(), CommandError> {
    let checked = project.check_scene_follows();
    checked.map_err(|(scene, problem)| {
        undo(project);
        broken(format!("scene {scene}: {problem}"))
    })
}

/// シーンと、その行のスロットを、位置 `from` から位置 `to` へ動かす。
fn move_scene(project: &mut Project, from: usize, to: usize) -> Result<(), CommandError> {
    let count = project.scenes.len();
    let (from, to) = (
        position(from, count, "scene")?,
        position(to, count, "scene")?,
    );
    let uneven = |track: &Track| track.clips.len() != count;
    if with_slots(project).any(|track| uneven(track)) {
        return Err(broken("a track does not have one slot for each scene"));
    }
    carry(&mut project.scenes, from, to);
    for track in with_slots(project) {
        carry(&mut track.clips, from, to);
    }
    Ok(())
}

/// `list` の `from` (0 始まり) のものを、`to` へ。どちらも `list` の中。
fn carry<T>(list: &mut Vec<T>, from: usize, to: usize) {
    let own = list.remove(from);
    list.insert(to, own);
}

fn insert_asset(project: &mut Project, asset: usize, value: &Asset) -> Result<(), CommandError> {
    let index = insertion(asset, project.assets.len(), "asset")?;
    check_asset_count(project.assets.len() + 1)?;
    value.source.check()?;
    project.assets.insert(index, value.clone());
    Ok(())
}

fn remove_asset(project: &mut Project, asset: usize, value: &Asset) -> Result<(), CommandError> {
    let index = position(asset, project.assets.len(), "asset")?;
    if project.assets.get(index) != Some(value) {
        return Err(broken(format!(
            "asset {asset} is not the one that was recorded"
        )));
    }
    check_unused(value.id, &asset_uses(project))?;
    project.assets.remove(index);
    Ok(())
}

/// ノートの変更が、オーディオのクリップを指している。
fn no_notes() -> CommandError {
    broken("an audio clip has no notes")
}

fn insert_note(
    project: &mut Project,
    places: &mut Places,
    (track, at, note): (usize, ClipAt, usize),
    value: &Note,
) -> Result<(), CommandError> {
    let clip = clip_at(project, places, track, at)?;
    let length_beats = clip.length_beats;
    let notes = clip.notes_mut().ok_or_else(no_notes)?;
    let index = insertion(note, notes.len(), "note")?;
    check_note_count(notes.len() + 1)?;
    check_note(value, length_beats)?;
    notes.insert(index, value.clone());
    Ok(())
}

fn remove_note(
    project: &mut Project,
    places: &mut Places,
    (track, at, note): (usize, ClipAt, usize),
    value: &Note,
) -> Result<(), CommandError> {
    let clip = clip_at(project, places, track, at)?;
    let notes = clip.notes_mut().ok_or_else(no_notes)?;
    let index = position(note, notes.len(), "note")?;
    if notes.get(index) != Some(value) {
        return Err(broken(format!(
            "note {note} of track {track} / {at} is not the one that was recorded"
        )));
    }
    notes.remove(index);
    Ok(())
}

impl Change {
    /// この変更で、クリップの場所 ([`Places`]) が変わりうるか。
    const fn moves_clips(&self) -> bool {
        match self {
            // シーンの数が変わると、曲の上のクリップの、数えはじめがずれる。
            Self::TrackAdded { .. }
            | Self::TrackRemoved { .. }
            | Self::TrackMoved { .. }
            | Self::SceneAdded { .. }
            | Self::SceneRemoved { .. }
            | Self::SceneMoved { .. }
            | Self::Slot { .. }
            | Self::Song { .. }
            | Self::SongMoved { .. } => true,
            Self::Tempo { .. }
            | Self::Transport { .. }
            | Self::Launch { .. }
            | Self::MasterVolume { .. }
            | Self::TrackName { .. }
            | Self::SceneName { .. }
            | Self::SceneFollow { .. }
            | Self::DeviceAdded { .. }
            | Self::DeviceRemoved { .. }
            | Self::DeviceMoved { .. }
            | Self::DeviceBypass { .. }
            | Self::Param { .. }
            | Self::Sample { .. }
            | Self::Pad { .. }
            | Self::PadParam { .. }
            | Self::Key { .. }
            | Self::Racks { .. }
            | Self::MacroValue { .. }
            | Self::Output { .. }
            | Self::Send { .. }
            | Self::StripValue { .. }
            | Self::StripSwitch { .. }
            | Self::StripMonitor { .. }
            | Self::ClipLength { .. }
            | Self::ClipAudio { .. }
            | Self::ClipLaunch { .. }
            | Self::Envelope { .. }
            | Self::SongLine { .. }
            | Self::NoteAdded { .. }
            | Self::NoteRemoved { .. }
            | Self::Note { .. }
            | Self::AssetAdded { .. }
            | Self::AssetRemoved { .. }
            | Self::AssetReplaced { .. }
            | Self::MappingAdded { .. }
            | Self::MappingRemoved { .. }
            | Self::MappingChanged { .. }
            | Self::Lfo { .. } => false,
        }
    }

    /// 変更を `project` に適用する。`Back` なら、逆向きに (取り消す)。`places` は、続けて当てる変更に同じものを渡す。
    ///
    /// # Errors
    ///
    /// いまの状態が、この変更の前提と合わないとき ([`CommandError::BrokenHistory`])、
    /// 適用したあとの値がコマンドの範囲の外になるとき。その場合、`project` は変わらない。
    #[expect(clippy::too_many_lines, reason = "組ごとのファイルに分けるまで (#392)")]
    pub(crate) fn apply(
        &self,
        project: &mut Project,
        places: &mut Places,
        direction: Direction,
    ) -> Result<(), CommandError> {
        use Direction::{Back, Forward};
        if self.moves_clips() {
            *places = Places::default();
        }
        match (self, direction) {
            (Self::Tempo { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if !project.tempo.same_bits(from) {
                    return Err(broken(format!("the tempo is not {from}")));
                }
                check_tempo(*to)?;
                project.tempo = *to;
                Ok(())
            }
            (Self::Transport { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if project.transport != *from {
                    return Err(broken("the transport settings differ".to_owned()));
                }
                to.check()?;
                project.transport = *to;
                Ok(())
            }
            (Self::Launch { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if project.launch != *from {
                    return Err(broken("the launch settings differ"));
                }
                project.launch = *to;
                Ok(())
            }
            (
                Self::ClipLaunch {
                    track,
                    scene,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, places, *track, ClipAt::Scene(*scene))?;
                if clip.launch != *from {
                    return Err(broken(format!(
                        "the launch settings of the clip at track {track} / scene {scene} differ"
                    )));
                }
                clip.launch = *to;
                let checked = check_track_follows(track_at(project, *track)?);
                if checked.is_err() {
                    clip_at(project, places, *track, ClipAt::Scene(*scene))?.launch = *from;
                }
                checked
            }
            (Self::TrackMoved { from, to }, _) => {
                let (from, to) = direction.pick(from, to);
                let count = project.tracks.len();
                let from = position(*from, count, "track")?;
                let to = position(*to, count, "track")?;
                carry(&mut project.tracks, from, to);
                Ok(())
            }
            (Self::TrackAdded { track, value }, Forward)
            | (Self::TrackRemoved { track, value }, Back) => insert_track(project, *track, value),
            (Self::TrackAdded { track, value }, Back)
            | (Self::TrackRemoved { track, value }, Forward) => {
                remove_track(project, *track, value)
            }
            (
                Self::TrackName {
                    track,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let target = track_at(project, *track)?;
                if target.name != *from {
                    return Err(broken(format!(
                        "the name of track {track} is not the one that was recorded"
                    )));
                }
                target.name.clone_from(to);
                Ok(())
            }
            (
                Self::DeviceAdded {
                    track,
                    device,
                    value,
                },
                Forward,
            )
            | (
                Self::DeviceRemoved {
                    track,
                    device,
                    value,
                },
                Back,
            ) => insert_device(project, *track, *device, value),
            (
                Self::DeviceAdded {
                    track,
                    device,
                    value,
                },
                Back,
            )
            | (
                Self::DeviceRemoved {
                    track,
                    device,
                    value,
                },
                Forward,
            ) => remove_device(project, *track, *device, value),
            (Self::DeviceMoved { track, from, to }, _) => {
                let (from, to) = direction.pick(from, to);
                move_device(project, *track, *from, *to)
            }
            (
                Self::DeviceBypass {
                    track_id,
                    device_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let target = device_by_id(project, *track_id, *device_id)?;
                if target.kind() == DeviceKind::Instrument {
                    return Err(ChainError::InstrumentIsFixed.into());
                }
                if target.bypassed != *from {
                    return Err(broken(format!(
                        "the bypass of device {device_id} of {} is not the one that was recorded",
                        track_id.named()
                    )));
                }
                target.bypassed = *to;
                Ok(())
            }
            (
                Self::Param {
                    track_id,
                    device_id,
                    param,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let target = device_by_id(project, *track_id, *device_id)?;
                let missing = ParamError::NoSuchParam {
                    device: target.kind(),
                    param: *param,
                };
                let current = target.settings.get(*param).ok_or(missing)?;
                if !current.same_bits(from) {
                    return Err(broken(format!(
                        "{param} of device {device_id} of {} is not {from}",
                        track_id.named()
                    )));
                }
                target.settings.set(*param, *to)?;
                Ok(())
            }
            (
                Self::Sample {
                    track_id,
                    device_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                if let Some(asset) = to {
                    check_asset_exists(project, *asset)?;
                }
                let target = device_by_id(project, *track_id, *device_id)?;
                match &mut target.settings {
                    DeviceSettings::Instrument { sample, .. } if sample == from => *sample = *to,
                    _ => {
                        return Err(broken(format!(
                            "the sample of {} is not the one that was recorded",
                            track_id.named()
                        )));
                    }
                }
                Ok(())
            }
            (
                Self::Pad {
                    track_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                put_pad(project, *track_id, from.as_deref(), to.as_deref())
            }
            (
                Self::PadParam {
                    track_id,
                    pad_id,
                    param,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let mut pads = track_by_id(project, *track_id)?.pads.iter_mut();
                let own = pads.find(|own| own.id == *pad_id);
                let own = own.filter(|own| own.get(*param).is_some_and(|now| now.same_bits(from)));
                let own = own.ok_or_else(|| {
                    broken(format!(
                        "{param} of pad {pad_id} of track {track_id} is not {from}"
                    ))
                })?;
                Ok(own.set(*param, *to)?)
            }
            (
                Self::Key {
                    track_id,
                    device_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let target = device_by_id(project, *track_id, *device_id)?;
                match target.settings.key_mut() {
                    Some(key) if key == from => *key = *to,
                    _ => {
                        return Err(broken(format!(
                            "the key of device {device_id} of {} is not the one that was recorded",
                            track_id.named()
                        )));
                    }
                }
                keep_routed(project, |project| {
                    let target = device_by_id(project, *track_id, *device_id);
                    if let Some(key) = target.ok().and_then(|device| device.settings.key_mut()) {
                        *key = *from;
                    }
                })
            }
            (
                Self::Racks {
                    track_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let racks = racks_by_id(project, *track_id)?;
                if racks != from {
                    return Err(broken(format!(
                        "the racks of {} are not the ones that were recorded",
                        track_id.named()
                    )));
                }
                racks.clone_from(to);
                Ok(())
            }
            (
                Self::MacroValue {
                    track_id,
                    macro_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let racks = racks_by_id(project, *track_id)?.iter_mut();
                let own = racks.flat_map(|own| &mut own.macros);
                let own = own.into_iter().find(|own| own.id == *macro_id);
                let own = own.filter(|own| own.value.same_bits(from));
                let own = own.ok_or_else(|| {
                    let host = track_id.named();
                    broken(format!("macro id:{macro_id} of {host} is not at {from}"))
                })?;
                own.check_value(*to)?;
                own.value = *to;
                Ok(())
            }
            (
                Self::StripValue {
                    track_id,
                    param,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let value = track_by_id(project, *track_id)?.strip.value_mut(*param);
                if !value.same_bits(from) {
                    return Err(broken(format!("{param} of track {track_id} is not {from}")));
                }
                param.check(*to)?;
                *value = *to;
                Ok(())
            }
            (
                Self::StripMonitor {
                    track_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let scenes = project.scenes.len();
                let track = track_by_id(project, *track_id)?;
                if track.strip.monitor != *from {
                    return Err(broken(format!(
                        "the monitor of track {track_id} is not {from}"
                    )));
                }
                track.strip.monitor = *to;
                track.check_role(scenes).map_err(|problem| {
                    track.strip.monitor = *from;
                    broken(format!("track {track_id}: {problem}"))
                })
            }
            (
                Self::StripSwitch {
                    track_id,
                    switch,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let scenes = project.scenes.len();
                let track = track_by_id(project, *track_id)?;
                if track.strip.switch(*switch) != *from {
                    return Err(broken(format!(
                        "the {switch:?} switch of track {track_id} is not {from}"
                    )));
                }
                *track.strip.switch_mut(*switch) = *to;
                track.check_role(scenes).map_err(|problem| {
                    *track.strip.switch_mut(*switch) = *from;
                    broken(problem)
                })
            }
            (
                Self::Output {
                    track_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let output = &mut track_by_id(project, *track_id)?.output;
                if output != from {
                    return Err(broken(format!(
                        "the output of track {track_id} is not the one that was recorded"
                    )));
                }
                *output = *to;
                keep_routed(project, |project| {
                    if let Ok(track) = track_by_id(project, *track_id) {
                        track.output = *from;
                    }
                })
            }
            (
                Self::Send {
                    track_id,
                    to: target,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let track = track_by_id(project, *track_id)?;
                let of = |send: &Option<TrackSend>| send.is_none_or(|send| send.to == *target);
                if track.send_to(*target) != from.as_ref() || !of(from) || !of(to) {
                    return Err(broken(format!(
                        "the send of track {track_id} to {target} is not the one that was recorded"
                    )));
                }
                put_send(&mut track.sends, *target, *to);
                let revert = |project: &mut Project| {
                    if let Ok(track) = track_by_id(project, *track_id) {
                        put_send(&mut track.sends, *target, *from);
                    }
                };
                if to.is_none() {
                    if let Err(error) = check_track_targets(track_by_id(project, *track_id)?) {
                        revert(project);
                        return Err(error);
                    }
                    keep_mapped(project, revert)?;
                }
                keep_routed(project, revert)
            }
            (Self::MasterVolume { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if !project.master.volume_db.same_bits(from) {
                    return Err(broken(format!("the master volume is not {from} dB")));
                }
                MixParam::VolumeDb.check(*to)?;
                project.master.volume_db = *to;
                Ok(())
            }
            (Self::AssetAdded { asset, value }, Forward)
            | (Self::AssetRemoved { asset, value }, Back) => insert_asset(project, *asset, value),
            (Self::AssetAdded { asset, value }, Back)
            | (Self::AssetRemoved { asset, value }, Forward) => {
                remove_asset(project, *asset, value)
            }
            (
                Self::AssetReplaced {
                    asset_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let mut assets = project.assets.iter_mut();
                let target = assets
                    .find(|asset| asset.id == *asset_id && asset.source == **from)
                    .ok_or_else(|| {
                        broken(format!("asset {asset_id} is not the one that was recorded"))
                    })?;
                to.check()?;
                target.source.clone_from(to);
                Ok(())
            }
            (Self::MappingAdded { mapping, value }, Forward)
            | (Self::MappingRemoved { mapping, value }, Back) => {
                insert_mapping(project, *mapping, value)
            }
            (Self::MappingAdded { mapping, value }, Back)
            | (Self::MappingRemoved { mapping, value }, Forward) => {
                let (index, _) = mapping_at(project, *mapping, value)?;
                project.mappings.remove(index);
                Ok(())
            }
            (
                Self::MappingChanged {
                    mapping,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                if (from.id, from.target) != (to.id, to.target) {
                    return Err(broken(format!(
                        "MIDI mapping {mapping} would become another one"
                    )));
                }
                mapping_at(project, *mapping, from)?;
                project.check_mapping(to)?;
                mapping_at(project, *mapping, from)?.1.clone_from(to);
                Ok(())
            }
            (
                Self::SceneName {
                    scene_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let mut scenes = project.scenes.iter_mut();
                let own = scenes.find(|own| own.id == *scene_id);
                let own = own.ok_or_else(|| broken(format!("there is no scene {scene_id}")))?;
                if own.name != *from {
                    return Err(broken(format!(
                        "the name of scene {scene_id} is not the one that was recorded"
                    )));
                }
                own.name.clone_from(to);
                Ok(())
            }
            (
                Self::SceneFollow {
                    scene_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                refollow(project, *scene_id, *from, *to)
            }
            (Self::SceneMoved { from, to }, _) => {
                let (from, to) = direction.pick(from, to);
                move_scene(project, *from, *to)
            }
            (Self::SceneAdded { scene, value }, Forward)
            | (Self::SceneRemoved { scene, value }, Back) => insert_scene(project, *scene, value),
            (Self::SceneAdded { scene, value }, Back)
            | (Self::SceneRemoved { scene, value }, Forward) => {
                remove_scene(project, *scene, value)
            }
            (
                Self::Slot {
                    track,
                    scene,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                if let Some(clip) = to {
                    check_clip(clip)?;
                    check_clip_asset(project, clip)?;
                }
                let role = track_at(project, *track)?.role;
                let slot = slot_at(project, *track, *scene)?;
                if to.as_ref().is_some_and(|clip| !role.holds(&clip.content)) {
                    return Err(broken(format!(
                        "track {track} is a {role}: it cannot hold this kind of clip"
                    )));
                }
                if slot.as_ref() != from.as_deref() {
                    return Err(broken(format!(
                        "slot track {track} / scene {scene} does not hold what was recorded"
                    )));
                }
                *slot = to.as_deref().cloned();
                let own = track_at(project, *track)?;
                let checked = check_track_follows(own).and_then(|()| check_track_targets(own));
                if checked.is_err() {
                    *slot_at(project, *track, *scene)? = from.as_deref().cloned();
                }
                checked
            }
            (
                Self::Song {
                    track_id,
                    removed,
                    added,
                },
                _,
            ) => {
                let (from, to) = direction.pick(removed, added);
                put_song(project, *track_id, from, to)
            }
            (Self::SongMoved { moved }, _) => {
                let moves = moved.iter().map(|own| {
                    let (from, to) = direction.pick(&own.before, &own.after);
                    (own.clip_id, *from, *to)
                });
                move_in_song(project, &moves.collect::<Vec<_>>())
            }
            (
                Self::ClipLength {
                    track,
                    at,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, places, *track, *at)?;
                if !clip.length_beats.same_bits(from) {
                    return Err(broken(format!(
                        "the clip at track {track} / {at} is not {from} beats long"
                    )));
                }
                check_clip_length(*to)?;
                if clip.notes().iter().any(|note| note.start >= *to) {
                    return Err(broken(format!(
                        "the clip at track {track} / {at} has notes beyond {to} beats"
                    )));
                }
                clip.length_beats = *to;
                Ok(())
            }
            (
                Self::ClipAudio {
                    track,
                    at,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, places, *track, *at)?;
                let recorded = from.asset == to.asset && clip.audio() == Some(&**from);
                if !recorded {
                    return Err(broken(format!(
                        "the clip at track {track} / {at} does not play what was recorded"
                    )));
                }
                to.check()?;
                clip.content = ClipContent::Audio(to.as_ref().clone());
                Ok(())
            }
            (
                Self::Envelope {
                    clip_id,
                    target,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let own = (*clip_id, *target);
                put_envelope(project, places, own, from.as_ref(), to.as_ref())
            }
            (
                Self::SongLine {
                    track_id,
                    target,
                    edit,
                },
                _,
            ) => put_song_line(project, (*track_id, *target), edit, direction),
            (
                Self::Lfo {
                    track_id,
                    lfo,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                put_lfo(project, (*track_id, *lfo), from.as_deref(), to.as_deref())
            }
            (
                Self::NoteAdded {
                    track,
                    at,
                    note,
                    value,
                },
                Forward,
            )
            | (
                Self::NoteRemoved {
                    track,
                    at,
                    note,
                    value,
                },
                Back,
            ) => insert_note(project, places, (*track, *at, *note), value),
            (
                Self::NoteAdded {
                    track,
                    at,
                    note,
                    value,
                },
                Back,
            )
            | (
                Self::NoteRemoved {
                    track,
                    at,
                    note,
                    value,
                },
                Forward,
            ) => remove_note(project, places, (*track, *at, *note), value),
            (
                Self::Note {
                    track,
                    at,
                    note,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, places, *track, *at)?;
                let length_beats = clip.length_beats;
                let notes = clip.notes_mut().ok_or_else(no_notes)?;
                let index = position(*note, notes.len(), "note")?;
                let recorded = |target: &Note| target == from && from.id == to.id;
                if !notes.get(index).is_some_and(recorded) {
                    return Err(broken(format!(
                        "note {note} of track {track} / {at} is not the one that was recorded"
                    )));
                }
                check_note(to, length_beats)?;
                let target = notes
                    .get_mut(index)
                    .ok_or_else(|| broken(format!("there is no note {note}")))?;
                target.clone_from(to);
                Ok(())
            }
        }
    }

    /// ノートの値の書き換えなら、そのノートの番号。
    const fn note_number(&self) -> Option<usize> {
        match self {
            Self::Note { note, .. } => Some(*note),
            _ => None,
        }
    }

    /// 前と後が、保存したバイトまで同じか。当てても当てなくても、同じ状態になる: 段から外してよい。
    ///
    /// `==` は、小数をビットまで見る (`SameBits`)。素の小数と [`ParamValue`] だけは、ここで `same_bits` を呼ぶ。
    pub(crate) fn changes_nothing(&self) -> bool {
        match self {
            Self::Tempo { before, after } | Self::ClipLength { before, after, .. } => {
                before.same_bits(after)
            }
            Self::MacroValue { before, after, .. }
            | Self::StripValue { before, after, .. }
            | Self::MasterVolume { before, after } => before.same_bits(after),
            Self::Param { before, after, .. } | Self::PadParam { before, after, .. } => {
                before.same_bits(after)
            }
            Self::Pad { before, after, .. } => before == after,
            Self::Transport { before, after } => before == after,
            Self::Launch { before, after } => before == after,
            Self::TrackName { before, after, .. } | Self::SceneName { before, after, .. } => {
                before == after
            }
            Self::TrackMoved { from, to }
            | Self::SceneMoved { from, to }
            | Self::DeviceMoved { from, to, .. } => from == to,
            Self::DeviceBypass { before, after, .. } | Self::StripSwitch { before, after, .. } => {
                before == after
            }
            Self::Sample { before, after, .. } => before == after,
            Self::Key { before, after, .. } | Self::Output { before, after, .. } => before == after,
            Self::Racks { before, after, .. } => before == after,
            Self::Send { before, after, .. } => before == after,
            Self::StripMonitor { before, after, .. } => before == after,
            Self::Slot { before, after, .. } => before == after,
            Self::Song { removed, added, .. } => removed == added,
            Self::SongMoved { moved } => moved.iter().all(|own| own.before == own.after),
            Self::ClipAudio { before, after, .. } => before == after,
            Self::ClipLaunch { before, after, .. } => before == after,
            Self::SceneFollow { before, after, .. } => before == after,
            Self::Envelope { before, after, .. } => before == after,
            Self::SongLine { edit, .. } => edit.changes_nothing(),
            Self::Note { before, after, .. } => before == after,
            Self::AssetReplaced { before, after, .. } => before == after,
            Self::Lfo { before, after, .. } => before == after,
            Self::MappingChanged { before, after, .. } => before == after,
            Self::TrackAdded { .. }
            | Self::TrackRemoved { .. }
            | Self::DeviceAdded { .. }
            | Self::DeviceRemoved { .. }
            | Self::SceneAdded { .. }
            | Self::SceneRemoved { .. }
            | Self::NoteAdded { .. }
            | Self::NoteRemoved { .. }
            | Self::AssetAdded { .. }
            | Self::AssetRemoved { .. }
            | Self::MappingAdded { .. }
            | Self::MappingRemoved { .. } => false,
        }
    }

    /// 値の書き換えなら、書き換えたパラメータの集まり (1 ビットが 1 つのパラメータ)。値が変わっていなければ 0。
    /// 足す・消す・入れ替える変更は `None`。
    ///
    /// パラメータの分け方: テンポ・トラックの名前・バイパス・クリップの長さは 1 つずつ。
    /// デバイスのパラメータは、変更が持つ名前で分ける ([`Change::followed_by`] が比べる)。
    /// ノートは「位置 (高さと開始)」「長さ」「強さ」の 3 つ (`note-move` が高さと開始を一緒に動かすので、位置は 1 つに数える)。
    fn touched(&self) -> Option<u16> {
        let bit = |differs: bool, bit: u16| if differs { 1 << bit } else { 0 };
        match self {
            Self::Tempo { before, after } | Self::ClipLength { before, after, .. } => {
                Some(bit(!before.same_bits(after), 0))
            }
            Self::Transport { before, after } => Some(before.differing(after)),
            Self::Launch { before, after } => Some(before.differing(*after)),
            Self::ClipLaunch { before, after, .. } => Some(before.differing(*after)),
            Self::ClipAudio { before, after, .. } => Some(before.differing(after)),
            Self::TrackName { before, after, .. } | Self::SceneName { before, after, .. } => {
                Some(bit(before != after, 0))
            }
            Self::DeviceBypass { before, after, .. } | Self::StripSwitch { before, after, .. } => {
                Some(bit(before != after, 0))
            }
            Self::StripMonitor { before, after, .. } => Some(bit(before != after, 0)),
            Self::SceneFollow { before, after, .. } => Some(bit(before != after, 0)),
            Self::StripValue { before, after, .. }
            | Self::MacroValue { before, after, .. }
            | Self::MasterVolume { before, after } => Some(bit(!before.same_bits(after), 0)),
            Self::Param { before, after, .. } | Self::PadParam { before, after, .. } => {
                Some(bit(!before.same_bits(after), 0))
            }
            // 足す・消すのは、値の書き換えではない。
            Self::Pad { before, after, .. } => before.as_ref()?.rewritten(after.as_ref()?),
            // 続けて動かすのは、チェーン 1 本の音量だけ。どのチェーンかは、[`Change::followed_by`] が比べる。
            Self::Racks { before, after, .. } => {
                let moved = racks::gain_moved(before, after).is_some();
                (moved || before == after).then(|| bit(moved, 0))
            }
            Self::Output { before, after, .. } | Self::Key { before, after, .. } => {
                Some(bit(before != after, 0))
            }
            Self::Sample { before, after, .. } => Some(bit(before != after, 0)),
            // 量と、前からかあとからかは、別のパラメータ。作る・消すのは、値の書き換えではない。
            Self::Send { before, after, .. } => {
                let (before, after) = (before.as_ref()?, after.as_ref()?);
                let louder = !before.level_db.same_bits(&after.level_db);
                Some(bit(louder, 0) | bit(before.pre != after.pre, 1))
            }
            // 作る・消すのは、値の書き換えではない。
            Self::Envelope { before, after, .. } => {
                let (before, after) = (before.as_ref()?, after.as_ref()?);
                Some(bit(before != after, 0))
            }
            Self::SongLine { edit, .. } => edit
                .keeps_the_line()
                .then(|| bit(!edit.changes_nothing(), 0)),
            // 足す・消すのと、動かす先が増える・減るのは、値の書き換えではない。
            Self::Lfo { before, after, .. } => before.as_ref()?.differing(after.as_ref()?),
            Self::Note { before, after, .. } => {
                let Note {
                    id,
                    pitch,
                    start,
                    length,
                    velocity,
                } = before;
                let moved = *pitch != after.pitch || !start.same_bits(&after.start);
                (*id == after.id).then_some(
                    bit(moved, 0)
                        | bit(!length.same_bits(&after.length), 1)
                        | bit(*velocity != after.velocity, 2),
                )
            }
            Self::SongMoved { moved } => {
                Some(bit(moved.iter().any(|own| own.before != own.after), 0))
            }
            Self::AssetAdded { .. }
            | Self::AssetRemoved { .. }
            | Self::AssetReplaced { .. }
            | Self::MappingAdded { .. }
            | Self::MappingRemoved { .. }
            | Self::MappingChanged { .. }
            | Self::TrackAdded { .. }
            | Self::TrackRemoved { .. }
            | Self::TrackMoved { .. }
            | Self::DeviceAdded { .. }
            | Self::DeviceRemoved { .. }
            | Self::DeviceMoved { .. }
            | Self::SceneAdded { .. }
            | Self::SceneRemoved { .. }
            | Self::SceneMoved { .. }
            | Self::Slot { .. }
            | Self::Song { .. }
            | Self::NoteAdded { .. }
            | Self::NoteRemoved { .. } => None,
        }
    }

    /// この変更のすぐあとに `next` を適用したのと同じ働きをする、1 つの変更。そう言い切れるときだけ `Some`:
    /// どちらも同じ宛先の同じパラメータの書き換えで、この変更のあとの値が `next` のまえの値とビットまで同じとき
    /// (モジュールの説明の「ジェスチャー」)。
    #[expect(clippy::too_many_lines, reason = "組ごとのファイルに分けるまで (#392)")]
    fn followed_by(&self, next: &Self) -> Option<Self> {
        let (mine, theirs) = (self.touched()?, next.touched()?);
        if mine != 0 && theirs != 0 && mine != theirs {
            return None;
        }
        match (self, next) {
            // 同じものを、続けて動かした。
            (Self::SongMoved { moved: mine }, Self::SongMoved { moved: theirs })
                if mine.len() == theirs.len() =>
            {
                let pairs = mine.iter().zip(theirs);
                let moved = pairs.map(|(own, next)| {
                    let goes_on = own.clip_id == next.clip_id && own.after == next.before;
                    goes_on.then_some(Moved {
                        after: next.after,
                        ..*own
                    })
                });
                Some(Self::SongMoved {
                    moved: moved.collect::<Option<_>>()?,
                })
            }
            (
                Self::Tempo { before, after },
                Self::Tempo {
                    before: joint,
                    after: newer,
                },
            ) if after.same_bits(joint) => Some(Self::Tempo {
                before: *before,
                after: *newer,
            }),
            (
                Self::Transport { before, after },
                Self::Transport {
                    before: joint,
                    after: newer,
                },
            ) if after == joint => Some(Self::Transport {
                before: *before,
                after: *newer,
            }),
            (
                Self::Launch { before, after },
                Self::Launch {
                    before: joint,
                    after: newer,
                },
            ) if after == joint => Some(Self::Launch {
                before: *before,
                after: *newer,
            }),
            (
                Self::ClipLaunch {
                    track,
                    scene,
                    before,
                    after,
                },
                Self::ClipLaunch {
                    track: same_track,
                    scene: same_scene,
                    before: joint,
                    after: newer,
                },
            ) if (track, scene) == (same_track, same_scene) && after == joint => {
                Some(Self::ClipLaunch {
                    track: *track,
                    scene: *scene,
                    before: *before,
                    after: *newer,
                })
            }
            (
                Self::ClipAudio {
                    track,
                    at,
                    before,
                    after,
                },
                Self::ClipAudio {
                    track: same_track,
                    at: same_at,
                    before: joint,
                    after: newer,
                },
            ) if (track, at) == (same_track, same_at) && after == joint => Some(Self::ClipAudio {
                track: *track,
                at: *at,
                before: before.clone(),
                after: newer.clone(),
            }),
            (
                Self::TrackName {
                    track,
                    before,
                    after,
                },
                Self::TrackName {
                    track: same,
                    before: joint,
                    after: newer,
                },
            ) if track == same && after == joint => Some(Self::TrackName {
                track: *track,
                before: before.clone(),
                after: newer.clone(),
            }),
            (
                Self::SceneName {
                    scene_id,
                    before,
                    after,
                },
                Self::SceneName {
                    scene_id: same,
                    before: joint,
                    after: newer,
                },
            ) if scene_id == same && after == joint => Some(Self::SceneName {
                scene_id: *scene_id,
                before: before.clone(),
                after: newer.clone(),
            }),
            (
                Self::SceneFollow {
                    scene_id,
                    before,
                    after,
                },
                Self::SceneFollow {
                    scene_id: same,
                    before: joint,
                    after: newer,
                },
            ) if scene_id == same && after == joint => Some(Self::SceneFollow {
                scene_id: *scene_id,
                before: *before,
                after: *newer,
            }),
            (
                Self::DeviceBypass {
                    track_id,
                    device_id,
                    before,
                    after,
                },
                Self::DeviceBypass {
                    track_id: same_track,
                    device_id: same_device,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, device_id) == (same_track, same_device) && after == joint => {
                Some(Self::DeviceBypass {
                    track_id: *track_id,
                    device_id: *device_id,
                    before: *before,
                    after: *newer,
                })
            }
            // 同じデバイス (ID が同じ) の、同じ名前のパラメータだけ。同じ位置にいる別のデバイスとは、まとめない。
            // 値を変えなかった変更でも、別のパラメータとはまとめない。
            (
                Self::Param {
                    track_id,
                    device_id,
                    param,
                    before,
                    after,
                },
                Self::Param {
                    track_id: same_track,
                    device_id: same_device,
                    param: same_param,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, device_id, param) == (same_track, same_device, same_param)
                && after.same_bits(joint) =>
            {
                Some(Self::Param {
                    track_id: *track_id,
                    device_id: *device_id,
                    param: *param,
                    before: *before,
                    after: *newer,
                })
            }
            (
                Self::StripValue {
                    track_id,
                    param,
                    before,
                    after,
                },
                Self::StripValue {
                    track_id: same_track,
                    param: same_param,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, param) == (same_track, same_param) && after.same_bits(joint) => {
                Some(Self::StripValue {
                    track_id: *track_id,
                    param: *param,
                    before: *before,
                    after: *newer,
                })
            }
            (
                Self::StripSwitch {
                    track_id,
                    switch,
                    before,
                    after,
                },
                Self::StripSwitch {
                    track_id: same_track,
                    switch: same_switch,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, switch) == (same_track, same_switch) && after == joint => {
                Some(Self::StripSwitch {
                    track_id: *track_id,
                    switch: *switch,
                    before: *before,
                    after: *newer,
                })
            }
            (
                Self::StripMonitor {
                    track_id,
                    before,
                    after,
                },
                Self::StripMonitor {
                    track_id: same_track,
                    before: joint,
                    after: newer,
                },
            ) if track_id == same_track && after == joint => Some(Self::StripMonitor {
                track_id: *track_id,
                before: *before,
                after: *newer,
            }),
            (
                Self::Output {
                    track_id,
                    before,
                    after,
                },
                Self::Output {
                    track_id: same_track,
                    before: joint,
                    after: newer,
                },
            ) if track_id == same_track && after == joint => Some(Self::Output {
                track_id: *track_id,
                before: *before,
                after: *newer,
            }),
            (
                Self::Send {
                    track_id,
                    to,
                    before,
                    after,
                },
                Self::Send {
                    track_id: same_track,
                    to: same_to,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, to) == (same_track, same_to) && after == joint => Some(Self::Send {
                track_id: *track_id,
                to: *to,
                before: *before,
                after: *newer,
            }),
            (
                Self::Envelope {
                    clip_id,
                    target,
                    before,
                    after,
                },
                Self::Envelope {
                    clip_id: same_clip,
                    target: same_target,
                    before: joint,
                    after: newer,
                },
            ) if (clip_id, target) == (same_clip, same_target) && after == joint => {
                Some(Self::Envelope {
                    clip_id: *clip_id,
                    target: *target,
                    before: before.clone(),
                    after: newer.clone(),
                })
            }
            // 離れた点の書き換えは、違うノートの書き換えと同じで、別の段になる。
            (
                Self::SongLine {
                    track_id,
                    target,
                    edit,
                },
                Self::SongLine {
                    track_id: same_track,
                    target: same_target,
                    edit: newer,
                },
            ) if (track_id, target) == (same_track, same_target) => Some(Self::SongLine {
                track_id: *track_id,
                target: *target,
                edit: edit.followed_by(newer)?,
            }),
            (
                Self::Lfo {
                    track_id,
                    lfo,
                    before,
                    after,
                },
                Self::Lfo {
                    track_id: same_track,
                    lfo: same_lfo,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, lfo) == (same_track, same_lfo) && after == joint => Some(Self::Lfo {
                track_id: *track_id,
                lfo: *lfo,
                before: before.clone(),
                after: newer.clone(),
            }),
            (
                Self::Pad {
                    track_id,
                    before,
                    after,
                },
                Self::Pad {
                    before: joint,
                    after: newer,
                    ..
                },
            ) if after == joint => Some(Self::Pad {
                track_id: *track_id,
                before: before.clone(),
                after: newer.clone(),
            }),
            (
                Self::PadParam {
                    track_id,
                    pad_id,
                    param,
                    before,
                    after,
                },
                Self::PadParam {
                    pad_id: same_pad,
                    param: same_param,
                    before: joint,
                    after: newer,
                    ..
                },
            ) if (pad_id, param) == (same_pad, same_param) && after.same_bits(joint) => {
                Some(Self::PadParam {
                    track_id: *track_id,
                    pad_id: *pad_id,
                    param: *param,
                    before: *before,
                    after: *newer,
                })
            }
            (
                Self::Racks {
                    track_id,
                    before,
                    after,
                },
                Self::Racks {
                    track_id: same_host,
                    before: joint,
                    after: newer,
                },
            ) if track_id == same_host
                && after == joint
                // どちらかが何も変えていない (動かして、はじめの値を通ったところも) なら、違うチェーンのものと混ざらない。
                && (before == after
                    || joint == newer
                    || racks::gain_moved(before, after) == racks::gain_moved(joint, newer)) =>
            {
                Some(Self::Racks {
                    track_id: *track_id,
                    before: before.clone(),
                    after: newer.clone(),
                })
            }
            (
                Self::MacroValue {
                    track_id,
                    macro_id,
                    before,
                    after,
                },
                Self::MacroValue {
                    macro_id: same_macro,
                    before: joint,
                    after: newer,
                    ..
                },
            ) if macro_id == same_macro && after.same_bits(joint) => Some(Self::MacroValue {
                track_id: *track_id,
                macro_id: *macro_id,
                before: *before,
                after: *newer,
            }),
            (
                Self::MasterVolume { before, after },
                Self::MasterVolume {
                    before: joint,
                    after: newer,
                },
            ) if after.same_bits(joint) => Some(Self::MasterVolume {
                before: *before,
                after: *newer,
            }),
            (
                Self::ClipLength {
                    track,
                    at,
                    before,
                    after,
                },
                Self::ClipLength {
                    track: same_track,
                    at: same_at,
                    before: joint,
                    after: newer,
                },
            ) if (track, at) == (same_track, same_at) && after.same_bits(joint) => {
                Some(Self::ClipLength {
                    track: *track,
                    at: *at,
                    before: *before,
                    after: *newer,
                })
            }
            (
                Self::Note {
                    track,
                    at,
                    note,
                    before,
                    after,
                },
                Self::Note {
                    track: same_track,
                    at: same_at,
                    note: same_note,
                    before: joint,
                    after: newer,
                },
            ) if (track, at, note) == (same_track, same_at, same_note) && after == joint => {
                Some(Self::Note {
                    track: *track,
                    at: *at,
                    note: *note,
                    before: before.clone(),
                    after: newer.clone(),
                })
            }
            _ => None,
        }
    }

    /// この変更が占める大きさの見積もり (バイト)。同じ変更なら、いつ数えても同じ数になる。
    ///
    /// 数えるのは中身の大きさ (文字列の長さ、ノートの数) で、確保してある容量ではない
    /// (保存して開き直しても同じ数になるように)。変更を作る側は、中身より大きな容量を持つ値を入れない
    /// (`notes-clear` の「あと」は、容量 0 の空の並び)。
    pub(crate) fn bytes(&self) -> usize {
        let heap = match self {
            Self::Tempo { .. }
            | Self::Transport { .. }
            | Self::Launch { .. }
            | Self::ClipLaunch { .. }
            | Self::ClipLength { .. }
            | Self::DeviceMoved { .. }
            | Self::TrackMoved { .. }
            | Self::SceneMoved { .. }
            | Self::DeviceBypass { .. }
            | Self::Param { .. }
            | Self::Sample { .. }
            | Self::PadParam { .. }
            | Self::Key { .. }
            | Self::MacroValue { .. }
            | Self::StripValue { .. }
            | Self::StripSwitch { .. }
            | Self::StripMonitor { .. }
            | Self::SceneFollow { .. }
            | Self::Output { .. }
            | Self::Send { .. }
            | Self::MasterVolume { .. }
            | Self::NoteAdded { .. }
            | Self::NoteRemoved { .. }
            | Self::Note { .. } => 0,
            Self::TrackAdded { value, .. } | Self::TrackRemoved { value, .. } => track_bytes(value),
            Self::DeviceAdded { .. } | Self::DeviceRemoved { .. } => size_of::<Device>(),
            Self::TrackName { before, after, .. } | Self::SceneName { before, after, .. } => {
                before.len() + after.len()
            }
            Self::SceneAdded { value, .. } | Self::SceneRemoved { value, .. } => value.name.len(),
            Self::ClipAudio { before, after, .. } => {
                2 * size_of::<AudioClip>() + before.heap_bytes() + after.heap_bytes()
            }
            Self::Envelope { before, after, .. } => [before, after]
                .into_iter()
                .flatten()
                .map(Envelope::heap_bytes)
                .sum(),
            Self::SongLine { edit, .. } => edit.heap_bytes(),
            Self::Lfo { before, after, .. } => [before, after]
                .into_iter()
                .flatten()
                .map(|own| lfo_bytes(own))
                .sum(),
            Self::Racks { before, after, .. } => racks_bytes(before) + racks_bytes(after),
            Self::Pad { before, after, .. } => [before, after]
                .into_iter()
                .flatten()
                .map(|own| pad_bytes(own))
                .sum(),
            Self::AssetAdded { value, .. } | Self::AssetRemoved { value, .. } => {
                size_of::<Asset>() + value.source.name.len()
            }
            Self::MappingAdded { value, .. } | Self::MappingRemoved { value, .. } => {
                size_of::<Mapping>() + value.heap_bytes()
            }
            Self::MappingChanged { before, after, .. } => {
                2 * size_of::<Mapping>() + before.heap_bytes() + after.heap_bytes()
            }
            Self::AssetReplaced { before, after, .. } => {
                2 * size_of::<AssetSource>() + before.name.len() + after.name.len()
            }
            Self::SongMoved { moved } => size_of_val(moved.as_slice()),
            Self::Song { removed, added, .. } => {
                removed.iter().chain(added).map(placement_bytes).sum()
            }
            Self::Slot { before, after, .. } => [before, after]
                .into_iter()
                .flatten()
                .map(|clip| size_of::<Clip>() + clip_heap_bytes(clip))
                .sum(),
        };
        size_of::<Self>() + heap
    }

    /// この変更で現れる配置。
    fn placements(&self) -> &[Placement] {
        match self {
            Self::Song { added, .. } => added,
            Self::TrackAdded { value, .. } => &value.song,
            _ => &[],
        }
    }

    /// この変更が (前向きにも逆向きにも) 使うアセットの中身。
    fn assets(&self) -> [Option<&AssetSource>; 2] {
        match self {
            Self::AssetAdded { value, .. } | Self::AssetRemoved { value, .. } => {
                [Some(&value.source), None]
            }
            Self::AssetReplaced { before, after, .. } => [Some(before), Some(after)],
            Self::Tempo { .. }
            | Self::MappingAdded { .. }
            | Self::MappingRemoved { .. }
            | Self::MappingChanged { .. }
            | Self::TrackAdded { .. }
            | Self::TrackRemoved { .. }
            | Self::TrackMoved { .. }
            | Self::TrackName { .. }
            | Self::DeviceAdded { .. }
            | Self::DeviceRemoved { .. }
            | Self::DeviceMoved { .. }
            | Self::DeviceBypass { .. }
            | Self::Param { .. }
            | Self::Sample { .. }
            | Self::Pad { .. }
            | Self::PadParam { .. }
            | Self::Key { .. }
            | Self::Racks { .. }
            | Self::MacroValue { .. }
            | Self::StripValue { .. }
            | Self::StripSwitch { .. }
            | Self::StripMonitor { .. }
            | Self::Output { .. }
            | Self::Send { .. }
            | Self::MasterVolume { .. }
            | Self::SceneAdded { .. }
            | Self::SceneRemoved { .. }
            | Self::SceneName { .. }
            | Self::SceneFollow { .. }
            | Self::SceneMoved { .. }
            | Self::Slot { .. }
            | Self::Song { .. }
            | Self::SongMoved { .. }
            | Self::ClipLength { .. }
            | Self::ClipLaunch { .. }
            | Self::ClipAudio { .. }
            | Self::Envelope { .. }
            | Self::SongLine { .. }
            | Self::Lfo { .. }
            | Self::NoteAdded { .. }
            | Self::NoteRemoved { .. }
            | Self::Note { .. }
            | Self::Launch { .. }
            | Self::Transport { .. } => [None, None],
        }
    }
}

fn clip_heap_bytes(clip: &Clip) -> usize {
    let envelopes = clip.envelopes.iter().map(Envelope::heap_bytes);
    clip.name.len()
        + clip.audio().map_or(0, AudioClip::heap_bytes)
        + size_of_val(clip.notes())
        + size_of_val(clip.envelopes.as_slice())
        + envelopes.sum::<usize>()
}

fn placement_bytes(placement: &Placement) -> usize {
    size_of::<Placement>() + clip_heap_bytes(&placement.clip)
}

fn lfo_bytes(lfo: &Lfo) -> usize {
    size_of::<Lfo>() + size_of_val(lfo.targets.as_slice())
}

fn racks_bytes(racks: &[Rack]) -> usize {
    let chains = racks.iter().flat_map(|rack| &rack.chains);
    let chains = chains
        .map(|own| size_of::<RackChain>() + own.name.len() + size_of_val(own.devices.as_slice()));
    let macros = racks.iter().flat_map(|rack| &rack.macros);
    let macros = macros.map(|own| {
        size_of::<Macro>() + own.name.len() + own.targets.len() * size_of::<MacroTarget>()
    });
    size_of_val(racks) + chains.sum::<usize>() + macros.sum::<usize>()
}

fn pad_bytes(pad: &Pad) -> usize {
    size_of::<Pad>() + pad.name.len()
}

fn track_bytes(track: &Track) -> usize {
    let clips: usize = track.clips.iter().flatten().map(clip_heap_bytes).sum();
    size_of::<Track>()
        + track.name.len()
        + track.devices.len() * size_of::<Device>()
        + racks_bytes(&track.racks)
        + track.pads.iter().map(pad_bytes).sum::<usize>()
        + track.sends.len() * size_of::<TrackSend>()
        + track.lfos.iter().map(lfo_bytes).sum::<usize>()
        + track.clips.len() * size_of::<Option<Clip>>()
        + clips
        + track.song.iter().map(placement_bytes).sum::<usize>()
        + size_of_val(track.lines.as_slice())
        + track.lines.iter().map(Envelope::heap_bytes).sum::<usize>()
}

/// `changes` (1 つの段) を順に適用する (`Back` なら、逆順に逆向きで)。途中で失敗したら、適用したぶんを戻す。
///
/// # Errors
///
/// [`Change::apply`] が失敗したとき、当て終えた姿で、デバイスの並びとラックの表が合わないとき ([`Reshaped`])。その場合、`project` は変わらない。
pub(crate) fn apply_all(
    changes: &[Change],
    project: &mut Project,
    direction: Direction,
) -> Result<(), CommandError> {
    let opposite = match direction {
        Direction::Forward => Direction::Back,
        Direction::Back => Direction::Forward,
    };
    let order: Vec<&Change> = match direction {
        Direction::Forward => changes.iter().collect(),
        Direction::Back => changes.iter().rev().collect(),
    };
    let mut places = Places::default();
    let mut reshaped = Reshaped::default();
    let mut done = 0;
    let mut applied = Ok(());
    for change in &order {
        applied = change.apply(project, &mut places, direction);
        if applied.is_err() {
            break;
        }
        reshaped.note(change, project);
        done += 1;
    }
    let applied = applied.and_then(|()| reshaped.check(project));
    if applied.is_err() {
        for change in order.iter().take(done).rev() {
            change.apply(project, &mut places, opposite)?;
        }
    }
    applied
}

/// 履歴の 1 段。Undo 1 回で取り消される変更のまとまり (コマンド 1 つ、バッチ 1 つ、ジェスチャー 1 つ)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    /// この変更を適用したあとの状態の位置。
    position: Position,
    changes: Vec<Change>,
}

impl Entry {
    fn bytes(&self) -> usize {
        size_of::<Self>() + self.changes.iter().map(Change::bytes).sum::<usize>()
    }

    /// この段のすぐあとに `changes` を適用したのと同じ働きをする、変更の並び。まとめられるときだけ `Some`:
    ///
    /// - どちらも変更がちょうど 1 つで、それが 1 つにできる ([`Change::followed_by`])。
    /// - どちらも、互いに違うつまみ ([`Dial`]) の書き換えだけの並びで、この段のつまみが `changes` にすべて入っていて、
    ///   つまみごとに 1 つにできる。`changes` にだけあるつまみは、そのまま足す。
    /// - どちらも、同じノートの書き換えが、同じ並び (クリップの並びの順) で続き、1 つずつ 1 つにできる (選んだノートを矢印で動かす)。
    ///
    /// `changes` にだけある、何も変えない変更は、数えない: この段に残さなかったものかもしれない。
    fn followed_by(&self, changes: &[Change]) -> Option<Vec<Change>> {
        if let ([mine], [next]) = (self.changes.as_slice(), changes) {
            return Some(vec![mine.followed_by(next)?]);
        }
        if in_note_order(&self.changes) && in_note_order(changes) {
            let mut mine = self.changes.iter().peekable();
            let mut merged = Vec::with_capacity(changes.len());
            for next in changes {
                match mine.next_if(|own| own.note_number() == next.note_number()) {
                    Some(own) => merged.push(own.followed_by(next)?),
                    None if next.changes_nothing() => {}
                    None => return None,
                }
            }
            return mine.next().is_none().then_some(merged);
        }
        let mut mine: HashMap<_, _> = dials(&self.changes)?.into_iter().collect();
        let merged =
            dials(changes)?
                .into_iter()
                .filter_map(|(dial, next)| match mine.remove(&dial) {
                    Some(before) => Some(before.followed_by(next)),
                    None => (!next.changes_nothing()).then(|| Some(next.clone())),
                });
        let merged: Option<Vec<Change>> = merged.collect();
        merged.filter(|_| mine.is_empty())
    }

    /// つまみの値と、線の書き換えだけか。
    fn is_of_dials(&self) -> bool {
        let mut changes = self.changes.iter();
        changes.all(|own| {
            matches!(own, Change::Envelope { .. } | Change::SongLine { .. })
                || dial_of(own).is_some()
        })
    }
}

/// 続けて動かすつまみ 1 つ。違うつまみの書き換えは、どちらを先にしても同じ結果になる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Dial {
    Param(DeviceId, ParamId),
    Pad(PadId, ParamId),
    Strip(TrackId, MixParam),
    Send(TrackId, TrackId),
    Envelope(ClipId, Automated),
    Line(Host<TrackId>, Automated),
    Macro(MacroId),
    Master,
}

impl Dial {
    /// `target` の、つまみの値。
    pub(crate) const fn value_of(host: Host<TrackId>, target: Automated) -> Self {
        match (host, target) {
            (_, Automated::DeviceParam { device, param }) => Self::Param(device, param),
            (Host::Track(track), Automated::TrackMix { param }) => Self::Strip(track, param),
            (Host::Track(track), Automated::SendLevel { to }) => Self::Send(track, to),
            // マスターのつまみは、音量だけ。
            (Host::Master, _) => Self::Master,
        }
    }
}

/// `change` が、つまみ 1 つの書き換えなら、そのつまみ。
fn dial_of(change: &Change) -> Option<Dial> {
    match change {
        Change::Param {
            device_id, param, ..
        } => Some(Dial::Param(*device_id, *param)),
        Change::PadParam { pad_id, param, .. } => Some(Dial::Pad(*pad_id, *param)),
        Change::StripValue {
            track_id, param, ..
        } => Some(Dial::Strip(*track_id, *param)),
        // 足す・消すのは、量の書き換えではない。
        Change::Send {
            track_id,
            to,
            before: Some(before),
            after: Some(after),
        } if before.pre == after.pre => Some(Dial::Send(*track_id, *to)),
        Change::Envelope {
            clip_id,
            target,
            before: Some(_),
            after: Some(_),
        } => Some(Dial::Envelope(*clip_id, *target)),
        Change::SongLine {
            track_id,
            target,
            edit,
        } if edit.keeps_the_line() => Some(Dial::Line(*track_id, *target)),
        Change::MacroValue { macro_id, .. } => Some(Dial::Macro(*macro_id)),
        Change::MasterVolume { .. } => Some(Dial::Master),
        _ => None,
    }
}

/// `changes` が、互いに違うつまみの書き換えだけなら、つまみと、その変更。
fn dials(changes: &[Change]) -> Option<Vec<(Dial, &Change)>> {
    let mut found = HashSet::with_capacity(changes.len());
    let own = changes.iter().map(|change| {
        let dial = dial_of(change)?;
        found.insert(dial).then_some((dial, change))
    });
    own.collect()
}

/// `changes` が、ノートの書き換えだけで、番号が増えていくか (だから、どれも違うノート)。いくつものノートをまとめて直すコマンドは、
/// 名指しの順によらず、この順に並べる ([`crate::NotesRef`])。違う順のもの (`batch`) は、まとめない。
fn in_note_order(changes: &[Change]) -> bool {
    changes.iter().all(|own| own.note_number().is_some())
        && changes.is_sorted_by(|a, b| a.note_number() < b.note_number())
}

/// 続けて行ったつまみの書き換え `changes` を、同じつまみなら 1 つにまとめたもの。
///
/// つなげるのは同じつまみだけなので、前のものは、つまみで引く: 演奏 1 回で、つまみ 2,000 個を 14 万回動かすことがある。
fn condensed(changes: impl IntoIterator<Item = (Dial, Change)>) -> Vec<Change> {
    let mut kept: Vec<Change> = Vec::new();
    let mut places: HashMap<Dial, Vec<usize>> = HashMap::new();
    for (dial, change) in changes {
        let own = places.entry(dial).or_default();
        let joined = own.iter().rev().find_map(|index| {
            let joined = kept.get(*index)?.followed_by(&change)?;
            Some((*index, joined))
        });
        if let Some((index, joined)) = joined {
            if let Some(own) = kept.get_mut(index) {
                *own = joined;
            }
        } else {
            own.push(kept.len());
            kept.push(change);
        }
    }
    kept
}

/// つまみ `turned` のうち、いちばん早く触り始めた位置。
fn earliest(turned: &[(Dial, Position)]) -> Option<u64> {
    turned.iter().map(|own| own.1 .0).min()
}

/// 新しい編集を、前の段にまとめる決まり。
#[derive(Debug, Clone, Copy)]
pub(crate) enum Grouping<'a> {
    /// 合言葉 ([`crate::history`] の「ジェスチャー」)。
    Gesture(Option<&'a str>),
    /// どのつまみも、その位置よりあとの書き換えと、合わせて 1 段にする。
    Since(&'a [(Dial, Position)]),
}

/// Undo / Redo の履歴。[`crate::Session`] が 1 つ持つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub(crate) struct History {
    /// いちばん古い変更 (`undo` の先頭) を取り消したあとの状態の位置。
    base: Position,
    /// 取り消せる変更 (古い順)。
    undo: VecDeque<Entry>,
    /// やり直せる変更 (最後に取り消したものが末尾)。
    redo: Vec<Entry>,
    /// 次に付ける位置の番号。
    next_position: u64,
    /// 続いているジェスチャーの合言葉。`undo` の末尾の段が、このジェスチャーで作られた。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gesture: Option<String>,
    /// `undo` と `redo` の大きさの合計。保存しない (読んだときに数え直す)。
    #[serde(skip)]
    bytes: usize,
}

/// ファイルの中の [`History`] (大きさの合計を持たない)。
#[derive(Deserialize)]
struct Stored {
    base: Position,
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
    next_position: u64,
    #[serde(default)]
    gesture: Option<String>,
}

impl From<Stored> for History {
    fn from(stored: Stored) -> Self {
        let bytes = stored
            .undo
            .iter()
            .chain(&stored.redo)
            .map(Entry::bytes)
            .sum();
        Self {
            base: stored.base,
            undo: stored.undo,
            redo: stored.redo,
            next_position: stored.next_position,
            gesture: stored.gesture,
            bytes,
        }
    }
}

impl Default for History {
    fn default() -> Self {
        Self {
            base: Position(0),
            undo: VecDeque::new(),
            redo: Vec::new(),
            next_position: 1,
            gesture: None,
            bytes: 0,
        }
    }
}

/// 読み込んだ履歴の、どこがおかしいか。番号は 1 始まりで、ファイルに並んでいる順。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryPlace {
    /// 履歴全体 (位置の番号)。
    Whole,
    /// Undo をすべて行ったあとの、いちばん古い状態。
    Oldest,
    Undo(usize),
    Redo(usize),
}

impl std::fmt::Display for HistoryPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Whole => write!(f, "history"),
            Self::Oldest => write!(f, "the state before the whole undo history"),
            Self::Undo(n) => write!(f, "undo history entry {n}"),
            Self::Redo(n) => write!(f, "redo history entry {n}"),
        }
    }
}

/// 読み込んだ履歴が、コマンドでは作れないものだった理由。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{place}: {problem}")]
pub struct InvalidHistory {
    pub place: HistoryPlace,
    pub problem: String,
}

impl History {
    /// 段を 1 つも持たない、いまの状態からの履歴。
    pub(crate) fn emptied(&self) -> Self {
        Self {
            base: self.position(),
            next_position: self.next_position,
            ..Self::default()
        }
    }

    /// いまの状態の位置。
    pub(crate) fn position(&self) -> Position {
        self.undo.back().map_or(self.base, |entry| entry.position)
    }

    /// Undo / Redo で戻ってきうるアセットの中身すべて。
    pub(crate) fn assets(&self) -> impl Iterator<Item = &AssetSource> {
        let entries = self.undo.iter().chain(&self.redo);
        let changes = entries.flat_map(|entry| &entry.changes);
        changes.flat_map(Change::assets).flatten()
    }

    pub(crate) fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub(crate) fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    /// 履歴が占める大きさの見積もり (バイト)。
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    /// 次の編集に付ける位置。番号が尽きていれば断る。
    ///
    /// # Errors
    ///
    /// 位置の番号が上限 ([`MAX_COUNTER`]) に達しているとき。
    pub(crate) fn fresh_position(&self) -> Result<Position, CommandError> {
        if !(1..=MAX_COUNTER).contains(&self.next_position) {
            return Err(CommandError::Exhausted("history positions"));
        }
        Ok(Position(self.next_position))
    }

    /// 適用し終えた編集を、履歴に 1 段として残す。Redo は消える。`position` は [`History::fresh_position`] で取ったもの。
    ///
    /// 前の段にまとめられるなら ([`Grouping`])、新しい段を作らずにまとめる。できなければ、何かを変える変更だけで、新しい段にする。
    /// 何も変えない編集なら、Redo も段も、そのまま (モジュールの説明の「何も変えない編集」)。
    /// そのあと、大きさが `budget` に収まるまで古い段を捨てる (いま残した段は捨てない)。
    pub(crate) fn record(
        &mut self,
        position: Position,
        mut changes: Vec<Change>,
        grouping: Grouping<'_>,
        budget: usize,
    ) {
        let (gesture, since, gathered) = match grouping {
            Grouping::Gesture(gesture) => (gesture, None, Vec::new()),
            Grouping::Since(turned) => (None, earliest(turned), self.gathered(turned)),
        };
        let continues = gesture.is_some() && self.gesture.as_deref() == gesture;
        if gathered.is_empty() && changes.iter().all(Change::changes_nothing) {
            // 違う合言葉を、続いていることにはしない: 直前の段は、その合言葉で作られていない。
            self.gesture = self.gesture.take().filter(|_| continues);
            return;
        }
        self.next_position = position.0 + 1;
        self.bytes -= self
            .redo
            .drain(..)
            .map(|entry| entry.bytes())
            .sum::<usize>();
        if !gathered.is_empty() {
            changes.splice(0..0, gathered);
        }
        self.gesture = gesture.map(str::to_owned);
        let merged = self.undo.back_mut().filter(|_| continues);
        let merged = merged.and_then(|last| Some((last.followed_by(&changes)?, last)));
        if let Some((merged, last)) = merged {
            // まとめると、段の大きさが変わることがある (名前の長さなど)。数え直す。
            let before = last.bytes();
            last.changes = merged;
            last.position = position;
            let after = last.bytes();
            self.bytes = self.bytes - before + after;
        } else {
            changes.retain(|own| !own.changes_nothing());
            let entry = Entry { position, changes };
            if !entry.changes.is_empty() {
                self.bytes += entry.bytes();
                self.undo.push_back(entry);
            } else if let Some(last) = self
                .undo
                .back_mut()
                .filter(|own| Some(own.position.0) > since)
            {
                // 集めたつまみが、触る前の値に戻っていた。あいだの段は、集めたぶんを抜いた状態になったので、番号も新しくする。
                last.position = position;
            }
        }
        while self.bytes > budget && self.undo.len() > 1 {
            if let Some(oldest) = self.undo.pop_front() {
                self.bytes -= oldest.bytes();
                self.base = oldest.position;
            }
        }
    }

    /// つまみ `turned` の、それぞれの位置よりあとの書き換えだけを、段から取り出して、まとめたもの。ほかの書き換えは、その段に残る。
    /// つまみと線の書き換えではない段があれば、そこまで: その前のものは、順を替えられない。
    fn gathered(&mut self, turned: &[(Dial, Position)]) -> Vec<Change> {
        let since = earliest(turned).unwrap_or(u64::MAX);
        let own = self.undo.iter().rev();
        let own = own.take_while(|own| own.position.0 > since && own.is_of_dials());
        let from = self.undo.len() - own.count();
        // 同じつまみが 2 度あれば、早いほうから。
        let mut starts: HashMap<Dial, u64> = HashMap::with_capacity(turned.len());
        for (dial, since) in turned {
            let own = starts.entry(*dial).or_insert(since.0);
            *own = since.0.min(*own);
        }
        let mut found = Vec::new();
        for mut entry in self.undo.split_off(from) {
            self.bytes -= entry.bytes();
            let at = entry.position.0;
            let mut rest = Vec::new();
            for change in entry.changes {
                let dial = dial_of(&change);
                let dial = dial.filter(|own| starts.get(own).is_some_and(|since| at > *since));
                match dial {
                    Some(dial) => found.push((dial, change)),
                    None => rest.push(change),
                }
            }
            entry.changes = rest;
            if !entry.changes.is_empty() {
                self.bytes += entry.bytes();
                self.undo.push_back(entry);
            }
        }
        condensed(found)
    }

    /// 続いているジェスチャーを終える。終えたジェスチャーの合言葉を返す ([`History::resume_gesture`] で元に戻せる)。
    pub(crate) fn take_gesture(&mut self) -> Option<String> {
        self.gesture.take()
    }

    /// [`History::take_gesture`] で終えたジェスチャーを、続いていたことにする。
    pub(crate) fn resume_gesture(&mut self, gesture: Option<String>) {
        self.gesture = gesture;
    }

    /// 直前の変更を取り消す。
    ///
    /// # Errors
    ///
    /// 取り消すものがないとき、変更がいまの状態に合わないとき。その場合、何も変わらない。
    pub(crate) fn undo(&mut self, project: &mut Project) -> Result<(), CommandError> {
        let last = self.undo.back().ok_or(CommandError::NothingToUndo)?;
        apply_all(&last.changes, project, Direction::Back)?;
        if let Some(entry) = self.undo.pop_back() {
            self.redo.push(entry);
        }
        self.gesture = None;
        Ok(())
    }

    /// 取り消した変更をやり直す。
    ///
    /// # Errors
    ///
    /// やり直すものがないとき、変更がいまの状態に合わないとき。その場合、何も変わらない。
    pub(crate) fn redo(&mut self, project: &mut Project) -> Result<(), CommandError> {
        let next = self.redo.last().ok_or(CommandError::NothingToRedo)?;
        apply_all(&next.changes, project, Direction::Forward)?;
        if let Some(entry) = self.redo.pop() {
            self.undo.push_back(entry);
        }
        self.gesture = None;
        Ok(())
    }

    /// ファイルから読んだ履歴を、端から端まで適用して確かめる。`project` はいまのプロジェクト (検査済みのもの)、
    /// `next_id` は次に配る ID。
    ///
    /// 確かめること: どの変更も、その時点の状態に合っていて、適用したあとの値がコマンドの範囲に収まること。
    /// 履歴を古い順にたどったとき、ID の指すものが途中で替わらないこと (消えた ID が、あとの段でまた現れない。
    /// 種類 (デバイスなら、どのデバイスか) や入っている先が変わらない。挿したデバイスの ID は、同じ段で抜いたものでもない。
    /// 同じ状態に同じ ID が 2 つない。まだ配っていない ID がない)。
    /// 位置の番号が、どれも別々で、次に付ける番号より小さいこと。続いているジェスチャーに、その編集があること。
    /// いまの状態から端まで戻って、進んで、また戻ったとき、いまの状態とビットまで同じものに帰ってくること。
    ///
    /// # Errors
    ///
    /// 上のどれかが崩れているとき。最初に見つけた 1 つを、場所つきで返す。
    pub(crate) fn validate(&self, project: &Project, next_id: u64) -> Result<(), InvalidHistory> {
        self.validate_positions()?;
        if let Some(key) = &self.gesture {
            // 続いているジェスチャーは、直前の段を作ったもの。合言葉の長さは、コマンドが受け付ける範囲。
            let problem = if self.undo.is_empty() {
                Some("a gesture is open, but there is no edit it could belong to".to_owned())
            } else if key.is_empty() || key.len() > MAX_GESTURE_BYTES {
                Some(format!(
                    "a gesture key must be 1 to {MAX_GESTURE_BYTES} bytes long"
                ))
            } else {
                None
            };
            if let Some(problem) = problem {
                return Err(InvalidHistory {
                    place: HistoryPlace::Whole,
                    problem,
                });
            }
        }
        let invalid = |place| move |problem: String| InvalidHistory { place, problem };
        let undo_place = |index: usize| HistoryPlace::Undo(index + 1);
        let redo_place = |index: usize| HistoryPlace::Redo(index + 1);

        // いちばん古い状態まで戻る。
        let mut state = project.clone();
        for (index, entry) in self.undo.iter().enumerate().rev() {
            apply_all(&entry.changes, &mut state, Direction::Back)
                .map_err(|error| invalid(undo_place(index))(error.to_string()))?;
        }
        state
            .validate()
            .map_err(|error| invalid(HistoryPlace::Oldest)(error.to_string()))?;
        let mut ids = Ids::of(&state, next_id).map_err(invalid(HistoryPlace::Oldest))?;
        let songs = state.tracks.iter().flat_map(|track| &track.song);
        let mut stems: BTreeMap<ClipId, HistoryPlace> = songs
            .filter_map(|own| Some((own.stem?, HistoryPlace::Oldest)))
            .collect();

        // そこから、いちばん新しい状態まで進む。途中でいまの状態を通るとき、ファイルにあるものと
        // ビットまで同じでなければならない (Undo → Redo で、保存したものと違う状態になる履歴を断る)。
        let stored = |state: &Project, place| {
            if state == project {
                return Ok(());
            }
            Err(invalid(place)(
                "undoing and redoing from here does not lead back to the current project"
                    .to_owned(),
            ))
        };
        let undo = self
            .undo
            .iter()
            .enumerate()
            .map(|(i, e)| (undo_place(i), e));
        let redo = self.redo.iter().enumerate().rev();
        for (place, entry) in undo.chain(redo.map(|(i, e)| (redo_place(i), e))) {
            if matches!(place, HistoryPlace::Redo(n) if n == self.redo.len()) {
                stored(&state, HistoryPlace::Whole)?;
            }
            ids.begin_entry();
            let mut places = Places::default();
            let mut reshaped = Reshaped::default();
            for change in &entry.changes {
                change
                    .apply(&mut state, &mut places, Direction::Forward)
                    .map_err(|error| invalid(place)(error.to_string()))?;
                reshaped.note(change, &state);
                ids.follow(change, &state).map_err(invalid(place))?;
            }
            reshaped
                .check(&state)
                .map_err(|error| invalid(place)(error.to_string()))?;
            for own in entry.changes.iter().flat_map(Change::placements) {
                stems.extend(own.stem.map(|stem| (stem, place)));
            }
        }
        // 分けたもとの ID が何だったかは、履歴を最後までたどってから決まる: 後で配られた ID を、前の状態が指していることもある。
        for (stem, place) in stems {
            ids.check_stem(stem).map_err(invalid(place))?;
        }
        // いちばん新しい状態から、いまの状態まで戻る。
        for (index, entry) in self.redo.iter().enumerate() {
            apply_all(&entry.changes, &mut state, Direction::Back)
                .map_err(|error| invalid(redo_place(index))(error.to_string()))?;
        }
        stored(&state, HistoryPlace::Whole)
    }

    fn validate_positions(&self) -> Result<(), InvalidHistory> {
        let whole = |problem: String| InvalidHistory {
            place: HistoryPlace::Whole,
            problem,
        };
        if !(1..=MAX_COUNTER + 1).contains(&self.next_position) {
            return Err(whole(format!(
                "the next position is {}, but it must be between 1 and {}",
                self.next_position,
                MAX_COUNTER + 1
            )));
        }
        let entries = self.undo.iter().chain(&self.redo);
        let mut seen = BTreeSet::new();
        for position in std::iter::once(self.base).chain(entries.map(|entry| entry.position)) {
            if position.0 >= self.next_position {
                return Err(whole(format!(
                    "it uses position {}, but the next position to hand out is {}",
                    position.0, self.next_position
                )));
            }
            if !seen.insert(position.0) {
                return Err(whole(format!(
                    "position {} names two different states",
                    position.0
                )));
            }
        }
        Ok(())
    }
}

/// ID を持つものの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Asset,
    Mapping,
    Scene,
    /// トラックは、その役割まで (役割は、作ったあとは変わらない)。
    Track(TrackRole),
    /// デバイスは、その種類まで。同じ ID のデバイスが別の種類になることは、ない
    /// (エンジンは、デバイスの状態を ID に結びつけて持つ)。
    Device(DeviceKind),
    Clip,
    /// 曲の上のクリップ。スロットのものとは、行き来しない (置くときは、新しい ID の写しになる)。
    Placed,
    Note,
    Lfo,
    Rack,
    RackChain,
    Macro,
    Pad,
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Asset => f.write_str("asset"),
            Self::Mapping => f.write_str("MIDI mapping"),
            Self::Scene => f.write_str("scene"),
            Self::Track(role) => write!(f, "{role}"),
            Self::Device(kind) => write!(f, "{kind} device"),
            Self::Clip => f.write_str("clip"),
            Self::Placed => f.write_str("clip in the song"),
            Self::Note => f.write_str("note"),
            Self::Lfo => f.write_str("LFO"),
            Self::Rack => f.write_str("rack"),
            Self::RackChain => f.write_str("rack chain"),
            Self::Macro => f.write_str("macro"),
            Self::Pad => f.write_str("pad"),
        }
    }
}

/// ID 1 つが指すもの: 種類と、それが入っているもの (クリップならトラック、ノートならクリップ) の ID。
type Named = (Kind, Option<u64>);

impl Kind {
    /// 同じ段の中で消えて現れるときに、入っているものが変わってよいか。別のトラックへ移せるのは、クリップだけ
    /// (中のノートは、クリップごと移るので、入っているクリップは変わらない)。
    const fn can_change_parent(self) -> bool {
        matches!(self, Self::Clip | Self::Placed)
    }
}

/// 履歴を古い順にたどりながら、ID の指すものを追う ([`History::validate`])。
struct Ids {
    next_id: u64,
    /// これまでに現れた ID すべて。
    known: BTreeMap<u64, Named>,
    /// いまの状態にある ID。
    alive: BTreeMap<u64, Named>,
    /// いまの段の中で消えた ID。同じ段の中でなら、同じものとして戻ってよい (スロットの入れ替え、クリップの移動)。
    removed_here: BTreeMap<u64, Named>,
}

fn clip_ids(clip: &Clip, kind: Kind, track: u64, out: &mut Vec<(u64, Named)>) {
    out.push((clip.id.raw(), (kind, Some(track))));
    let notes = clip.notes().iter();
    out.extend(notes.map(|note| (note.id.raw(), (Kind::Note, Some(clip.id.raw())))));
}

fn device_named(device: &Device, track: Option<u64>) -> Named {
    (Kind::Device(device.kind()), track)
}

fn rack_ids(racks: &[Rack], track: Option<u64>, out: &mut Vec<(u64, Named)>) {
    for rack in racks {
        out.push((rack.id.raw(), (Kind::Rack, track)));
        let chains = rack.chains.iter();
        let named = (Kind::RackChain, Some(rack.id.raw()));
        out.extend(chains.map(|own| (own.id.raw(), named)));
        let named = (Kind::Macro, Some(rack.id.raw()));
        out.extend(rack.macros.iter().map(|own| (own.id.raw(), named)));
    }
}

fn track_ids(track: &Track, out: &mut Vec<(u64, Named)>) {
    out.push((track.id.raw(), (Kind::Track(track.role), None)));
    let devices = track.devices.iter();
    out.extend(devices.map(|device| (device.id.raw(), device_named(device, Some(track.id.raw())))));
    rack_ids(&track.racks, Some(track.id.raw()), out);
    let pads = track.pads.iter();
    out.extend(pads.map(|pad| (pad.id.raw(), (Kind::Pad, Some(track.id.raw())))));
    let lfos = track.lfos.iter();
    out.extend(lfos.map(|lfo| (lfo.id.raw(), (Kind::Lfo, Some(track.id.raw())))));
    for clip in track.clips.iter().flatten() {
        clip_ids(clip, Kind::Clip, track.id.raw(), out);
    }
    for own in &track.song {
        clip_ids(&own.clip, Kind::Placed, track.id.raw(), out);
    }
}

impl Ids {
    fn of(project: &Project, next_id: u64) -> Result<Self, String> {
        let mut all = Vec::new();
        all.extend(
            project
                .scenes
                .iter()
                .map(|scene| (scene.id.raw(), (Kind::Scene, None))),
        );
        let assets = project.assets.iter();
        all.extend(assets.map(|asset| (asset.id.raw(), (Kind::Asset, None))));
        let mappings = project.mappings.iter();
        all.extend(mappings.map(|mapping| (mapping.id.raw(), (Kind::Mapping, None))));
        for track in &project.tracks {
            track_ids(track, &mut all);
        }
        let master = project.master.devices.iter();
        all.extend(master.map(|device| (device.id.raw(), device_named(device, None))));
        rack_ids(&project.master.racks, None, &mut all);
        let mut ids = Self {
            next_id,
            known: BTreeMap::new(),
            alive: BTreeMap::new(),
            removed_here: BTreeMap::new(),
        };
        ids.add(&all)?;
        Ok(ids)
    }

    fn begin_entry(&mut self) {
        self.removed_here.clear();
    }

    fn add(&mut self, added: &[(u64, Named)]) -> Result<(), String> {
        for &(id, named) in added {
            if id >= self.next_id {
                return Err(format!(
                    "it uses id {id}, but the next id to hand out is {}: ids at or above it are not in use yet",
                    self.next_id
                ));
            }
            if self.alive.contains_key(&id) {
                return Err(format!(
                    "id {id} is used more than once, but every track, device, rack, pad, scene, clip, note and asset needs its own id"
                ));
            }
            if let Some(&(was_kind, was_parent)) = self.known.get(&id) {
                let (kind, parent) = named;
                if !self.removed_here.contains_key(&id) {
                    return Err(format!(
                        "id {id} was removed earlier in the history, but it is back here: an id is never used again"
                    ));
                }
                if was_kind != kind {
                    return Err(format!(
                        "id {id} was a {was_kind} earlier in the history, but here it is a {kind}"
                    ));
                }
                if was_parent != parent && !kind.can_change_parent() {
                    let name = |parent: Option<u64>| {
                        parent.map_or_else(|| "nothing".to_owned(), |p| format!("id {p}"))
                    };
                    return Err(format!(
                        "id {id} belonged to {} earlier in the history, but here it belongs to {}",
                        name(was_parent),
                        name(parent)
                    ));
                }
            }
            self.known.insert(id, named);
            self.alive.insert(id, named);
        }
        Ok(())
    }

    /// 株が、曲の上のクリップに配ったことのある ID か。もう消えていてもよい。一度も現れなかったもの (履歴から落ちた配置のもの) は、番号の範囲だけを
    /// 見る。履歴をたどり終えてから呼ぶ。
    fn check_stem(&self, stem: ClipId) -> Result<(), String> {
        if !(1..self.next_id).contains(&stem.raw()) {
            return Err(format!(
                "a placement was split from {stem}, which is not in use yet"
            ));
        }
        match self.known.get(&stem.raw()) {
            Some((kind, _)) if *kind != Kind::Placed => Err(format!(
                "a placement was split from {stem}, but that is a {kind}"
            )),
            _ => Ok(()),
        }
    }

    fn remove(&mut self, removed: &[(u64, Named)]) {
        for (id, _) in removed {
            if let Some(named) = self.alive.remove(id) {
                self.removed_here.insert(*id, named);
            }
        }
    }

    /// 前向きに適用し終えた `change` で、消えた ID と現れた ID を追う。`project` は適用したあとの状態。
    fn follow(&mut self, change: &Change, project: &Project) -> Result<(), String> {
        let track_id = |track: usize| {
            let found = track.checked_sub(1).and_then(|i| project.tracks.get(i));
            found.map(|track| track.id.raw())
        };
        let host_id = |host: Host<usize>| host.track().and_then(track_id);
        let clip_id = |track: usize, at: ClipAt| {
            let track = track.checked_sub(1).and_then(|i| project.tracks.get(i))?;
            match at {
                ClipAt::Scene(scene) => {
                    let slot = scene.checked_sub(1).and_then(|i| track.clips.get(i))?;
                    slot.as_ref().map(|clip| clip.id.raw())
                }
                ClipAt::Clip(clip) => Some(clip.raw()),
            }
        };
        let (mut removed, mut added) = (Vec::new(), Vec::new());
        match change {
            Change::Tempo { .. }
            | Change::Transport { .. }
            | Change::Launch { .. }
            | Change::ClipLaunch { .. }
            | Change::TrackName { .. }
            | Change::TrackMoved { .. }
            | Change::SceneName { .. }
            | Change::SceneFollow { .. }
            | Change::SceneMoved { .. }
            // 曲のクリップは、入っているトラックが変わってよい ([`Kind::can_change_parent`])。
            | Change::SongMoved { .. }
            | Change::DeviceMoved { .. }
            | Change::DeviceBypass { .. }
            | Change::Param { .. }
            | Change::Sample { .. }
            | Change::PadParam { .. }
            | Change::Key { .. }
            | Change::MacroValue { .. }
            | Change::StripValue { .. }
            | Change::StripSwitch { .. }
            | Change::StripMonitor { .. }
            | Change::Output { .. }
            | Change::Send { .. }
            | Change::MasterVolume { .. }
            | Change::ClipLength { .. }
            | Change::ClipAudio { .. }
            | Change::Envelope { .. }
            | Change::SongLine { .. }
            | Change::Note { .. }
            | Change::MappingChanged { .. }
            | Change::AssetReplaced { .. } => {}
            Change::Lfo {
                track_id,
                before,
                after,
                ..
            } => {
                let named = |own: &Lfo| (own.id.raw(), (Kind::Lfo, Some(track_id.raw())));
                match (before, after) {
                    (Some(own), None) => removed.push(named(own)),
                    (None, Some(own)) => added.push(named(own)),
                    (Some(_), Some(_)) | (None, None) => {}
                }
            }
            Change::Pad {
                track_id,
                before,
                after,
            } => {
                let named = |own: &Pad| (own.id.raw(), (Kind::Pad, Some(track_id.raw())));
                removed.extend(before.as_deref().map(named));
                added.extend(after.as_deref().map(named));
            }
            // 前の表のものがすべて消え、後の表のものがすべて現れる: 残ったものも、別のラックへ移っていないかを見る。
            Change::Racks {
                track_id,
                before,
                after,
            } => {
                let host = track_id.track().map(Raw::raw);
                rack_ids(before, host, &mut removed);
                rack_ids(after, host, &mut added);
            }
            Change::MappingAdded { value, .. } => {
                added.push((value.id.raw(), (Kind::Mapping, None)));
            }
            Change::MappingRemoved { value, .. } => {
                removed.push((value.id.raw(), (Kind::Mapping, None)));
            }
            Change::AssetAdded { value, .. } => added.push((value.id.raw(), (Kind::Asset, None))),
            Change::AssetRemoved { value, .. } => {
                removed.push((value.id.raw(), (Kind::Asset, None)));
            }
            Change::DeviceAdded { track, value, .. } => {
                // 挿すデバイスは、いつも新しい ID を持つ (`device-insert`)。同じ段で抜いた ID でも、挿し直せない。
                // 戻ってよいのは、トラックごと戻るとき (`TrackAdded`) だけで、そのときも種類は同じ。
                let id = value.id.raw();
                if self.removed_here.contains_key(&id) {
                    return Err(format!(
                        "device id {id} was removed in this step and is inserted again: \
                         an inserted device always gets an id that was never used"
                    ));
                }
                added.push((id, device_named(value, host_id(*track))));
            }
            Change::DeviceRemoved { track, value, .. } => {
                removed.push((value.id.raw(), device_named(value, host_id(*track))));
            }
            Change::TrackAdded { value, .. } => track_ids(value, &mut added),
            Change::TrackRemoved { value, .. } => track_ids(value, &mut removed),
            Change::SceneAdded { value, .. } => added.push((value.id.raw(), (Kind::Scene, None))),
            Change::SceneRemoved { value, .. } => {
                removed.push((value.id.raw(), (Kind::Scene, None)));
            }
            Change::Slot {
                track,
                before,
                after,
                ..
            } => {
                if let Some(track) = track_id(*track) {
                    if let Some(clip) = before {
                        clip_ids(clip, Kind::Clip, track, &mut removed);
                    }
                    if let Some(clip) = after {
                        clip_ids(clip, Kind::Clip, track, &mut added);
                    }
                }
            }
            Change::Song {
                track_id,
                removed: gone,
                added: new,
            } => {
                let track = track_id.raw();
                for own in gone {
                    clip_ids(&own.clip, Kind::Placed, track, &mut removed);
                }
                for own in new {
                    clip_ids(&own.clip, Kind::Placed, track, &mut added);
                }
            }
            Change::NoteAdded {
                track, at, value, ..
            } => added.push((value.id.raw(), (Kind::Note, clip_id(*track, *at)))),
            Change::NoteRemoved {
                track, at, value, ..
            } => removed.push((value.id.raw(), (Kind::Note, clip_id(*track, *at)))),
        }
        self.remove(&removed);
        self.add(&added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::difference::tests::{commands, stage};
    use crate::ids::IdAllocator;
    use crate::{Command, Session};

    fn tempo(before: f64, after: f64) -> Vec<Change> {
        vec![Change::Tempo { before, after }]
    }

    /// 前のものを、うしろから 1 つずつ見る [`condensed`]。つまみで引いても、これと同じになる。
    fn condensed_one_by_one(changes: Vec<Change>) -> Vec<Change> {
        let mut kept: Vec<Change> = Vec::new();
        for change in changes {
            let joined = kept.iter_mut().rev().find_map(|own| {
                let joined = own.followed_by(&change)?;
                Some((own, joined))
            });
            match joined {
                Some((own, joined)) => *own = joined,
                None => kept.push(change),
            }
        }
        kept
    }

    /// トラック 3 本の、つまみと線の書き換え。
    fn any_turn() -> impl proptest::strategy::Strategy<Value = Command> {
        use proptest::prelude::*;
        let param = || prop_oneof![Just(MixParam::Pan), Just(MixParam::VolumeDb)];
        let value = || (0_u8..4).prop_map(|own| f32::from(own) / 4.0);
        let line = (
            1_usize..=3,
            param(),
            prop::collection::vec(value(), 1..3),
            any::<bool>(),
        );
        prop_oneof![
            4 => (1_usize..=3, param(), value()).prop_map(|(track, param, value)| Command::TrackSetMix {
                track: track.into(),
                param,
                value,
            }),
            1 => value().prop_map(|volume_db| Command::MasterSetVolume { volume_db }),
            3 => line.prop_map(|(track, param, values, in_song)| Command::EnvelopeSet {
                track: track.into(),
                scene: if in_song { crate::LineHome::Song } else { 1.into() },
                target: crate::EnvelopeTarget::TrackMix { param },
                points: (0_u32..).zip(values).map(|(at, own)| format!("{at}:{own}").parse().expect("a point")).collect(),
            }),
        ]
    }

    proptest::proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        #[test]
        fn condensing_by_dial_is_the_same_as_looking_at_every_change(
            turns in proptest::collection::vec(any_turn(), 1..60),
        ) {
            let mut session = Session::default();
            session.dispatch(&Command::SceneAdd { name: "A".to_owned() }).expect("scene");
            for name in ["1", "2", "3"] {
                session.dispatch(&Command::TrackAdd { name: name.to_owned() }).expect("track");
            }
            for track in 1..=3_usize {
                let name = "c".to_owned();
                session.dispatch(&Command::ClipSet { track: track.into(), scene: 1.into(), name }).expect("clip");
            }
            let mut changes = Vec::new();
            for turn in &turns {
                let mut project = session.project().clone();
                let mut ids = IdAllocator::after(project.max_id());
                let crate::command::Route::Edit(edit) = turn.route() else { panic!("an edit") };
                let planned = project.plan(edit, &mut ids).expect("plan");
                apply_all(&planned, &mut project, Direction::Forward).expect("apply");
                changes.extend(planned);
                session.dispatch(turn).expect("turn");
            }
            let own: Vec<_> = changes.into_iter().filter_map(|own| Some((dial_of(&own)?, own))).collect();
            let slow = condensed_one_by_one(own.iter().map(|own| own.1.clone()).collect());
            proptest::prop_assert_eq!(condensed(own), slow);
        }
    }

    /// 上限を小さくして、古い段から捨てられることを見る。
    #[test]
    fn the_oldest_entries_are_evicted_and_the_rest_still_undo_and_redo() {
        let one = Entry {
            position: Position(1),
            changes: tempo(1.0, 2.0),
        }
        .bytes();
        let budget = one * 3;
        let mut history = History::default();
        let mut project = Project::default();
        let mut states = vec![project.clone()];
        for step in 0..10 {
            let changes = tempo(project.tempo, 100.0 + f64::from(step));
            apply_all(&changes, &mut project, Direction::Forward).expect("apply");
            let position = history.fresh_position().expect("position");
            history.record(position, changes, Grouping::Gesture(None), budget);
            states.push(project.clone());
            assert!(
                history.bytes() <= budget,
                "step {step}: {}",
                history.bytes()
            );
        }
        assert_eq!(history.undo_depth(), 3);
        assert_eq!(history.bytes(), one * 3);
        // 残った 3 段は、取り消せて、やり直せる。捨てた段より前には戻れない。
        for expected in states.iter().rev().skip(1).take(3) {
            history.undo(&mut project).expect("undo");
            assert_eq!(&project, expected);
        }
        assert_eq!(history.undo(&mut project), Err(CommandError::NothingToUndo));
        assert_eq!(
            history.position(),
            Position(7),
            "捨てた最後の段のあとの位置"
        );
        for expected in states.iter().skip(8) {
            history.redo(&mut project).expect("redo");
            assert_eq!(&project, expected);
        }
        history
            .validate(&project, 1)
            .expect("捨てたあとの履歴も検査を通る");
    }

    #[test]
    fn the_newest_entry_stays_even_when_it_alone_is_over_the_budget() {
        let mut history = History::default();
        for step in 0..3 {
            let position = history.fresh_position().expect("position");
            history.record(
                position,
                tempo(1.0, f64::from(step) + 2.0),
                Grouping::Gesture(None),
                1,
            );
            assert_eq!(history.undo_depth(), 1);
        }
        assert_eq!(history.position(), Position(3));
    }

    #[test]
    fn the_byte_count_is_the_sum_of_the_entries_through_edits_undo_redo_and_json() {
        let mut session = Session::demo();
        let sum = |session: &Session| {
            let history = &session.history;
            history
                .undo
                .iter()
                .chain(&history.redo)
                .map(Entry::bytes)
                .sum::<usize>()
        };
        let commands = [
            Command::TempoSet { bpm: 100.0 },
            Command::TrackRemove { track: 2.into() },
            Command::Undo,
            Command::NotesClear {
                track: 1.into(),
                scene: 1.into(),
            },
            Command::Undo,
            Command::Redo,
            Command::TrackAdd {
                name: "New".to_owned(),
            },
        ];
        for command in &commands {
            session.dispatch(command).expect("dispatch");
            assert_eq!(session.history_bytes(), sum(&session), "{command:?}");
            let json = serde_json::to_string(&session).expect("json");
            let back: Session = serde_json::from_str(&json).expect("back");
            assert_eq!(back.history_bytes(), session.history_bytes());
        }
        assert!(session.history_bytes() > 0);
    }

    /// 覚えた場所は、どの変更のあとでも、いまの場所と同じか、忘れている。どちらの向きでも。
    #[test]
    fn remembered_places_are_forgotten_when_clips_move() {
        use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
        let start = stage();
        let mut runner = TestRunner::new_with_rng(
            Config {
                failure_persistence: None,
                ..aoto_cases::usual(200)
            },
            TestRng::deterministic_rng(RngAlgorithm::ChaCha),
        );
        let forgot = std::cell::RefCell::new(BTreeMap::<&str, usize>::new());
        let done = runner.run(&commands(), |commands| {
            let mut session = start.clone();
            let mut project = start.project().clone();
            let mut places = Places::default();
            let mut turn = |change: &Change, project: &mut Project, direction| {
                // 2 度尋ねて、表を作らせる。
                let clip = places_of(project).next().map(|(clip, _)| clip);
                for clip in [clip, clip].into_iter().flatten() {
                    places.of(project, clip);
                }
                let applied = change.apply(project, &mut places, direction);
                applied.expect("a change of the history");
                if let Places::Known(known) = &places {
                    assert_eq!(known, &places_of(project).collect(), "{change:?}");
                } else if change.moves_clips() {
                    let name = match change {
                        Change::TrackAdded { .. } => "track added",
                        Change::TrackRemoved { .. } => "track removed",
                        Change::SceneAdded { .. } => "scene added",
                        Change::SceneRemoved { .. } => "scene removed",
                        Change::TrackMoved { .. } => "track moved",
                        Change::SceneMoved { .. } => "scene moved",
                        Change::Slot { .. } => "slot",
                        _ => "song",
                    };
                    *forgot.borrow_mut().entry(name).or_default() += 1;
                }
            };
            for command in &commands {
                let position = session.position();
                if session.dispatch(command).is_err() || session.position() == position {
                    continue;
                }
                let step = &session.history.undo.back().expect("a step").changes;
                for change in step {
                    turn(change, &mut project, Direction::Forward);
                    turn(change, &mut project, Direction::Back);
                    turn(change, &mut project, Direction::Forward);
                }
                assert_eq!(&project, session.project());
            }
            Ok(())
        });
        done.unwrap_or_else(|error| panic!("{error}"));
        let forgot = forgot.into_inner();
        assert_eq!(forgot.len(), 8, "{forgot:?}");
        assert!(forgot.values().all(|count| *count >= 5), "{forgot:?}");
    }

    /// 古い表を渡しても、頼んだクリップを返す。1 度だけの問いでは、表を作らない。
    #[test]
    fn a_stale_place_is_never_trusted() {
        let mut project = stage().project().clone();
        let mut places = Places::default();
        let all: Vec<ClipId> = places_of(&project).map(|(clip, _)| clip).collect();
        places.of(&mut project, all[0]);
        assert!(matches!(places, Places::Asked));
        places.of(&mut project, all[0]);
        // 覚えたまま、トラックを入れ替える。
        project.tracks.swap(0, 1);
        project.tracks[2].clips[0] = None;
        let now: BTreeMap<ClipId, Place> = places_of(&project).collect();
        assert!(matches!(&places, Places::Known(known) if *known != now));
        for clip in all {
            assert_eq!(places.of(&mut project, clip), now.get(&clip).copied());
        }
    }

    /// レビュー (#82): `notes-clear` の「あと」は、ノートの並びを写してから空にしていたので、
    /// 4096 ノートぶんの容量を持ったままだった。履歴の大きさ ([`History::bytes`]) は中身で数えるので、
    /// 数えられないメモリが残る。容量は、メモリの確保のしかたによらず 0 と言える。
    #[test]
    fn a_cleared_clip_in_the_history_holds_no_spare_capacity() {
        let mut session = Session::demo();
        let (track, scene) = (1.into(), 1.into());
        let notes = session.project().tracks[0].clips[0]
            .as_ref()
            .expect("clip")
            .notes()
            .len();
        assert!(notes > 0);
        session
            .dispatch(&Command::NotesClear { track, scene })
            .expect("clear");
        let entry = session.history.undo.back().expect("entry");
        let [Change::Slot {
            before: Some(before),
            after: Some(after),
            ..
        }] = entry.changes.as_slice()
        else {
            panic!("{:?}", entry.changes);
        };
        assert_eq!(before.notes().len(), notes);
        assert!(matches!(&after.content, ClipContent::Notes(notes) if notes.capacity() == 0));
        // 数えた大きさは、中身の大きさ (ノート `notes` 個ぶんが 1 度だけ入る)。
        let counted = size_of::<Entry>()
            + size_of::<Change>()
            + 2 * size_of::<Clip>()
            + before.name.len()
            + after.name.len()
            + size_of_val(before.notes());
        assert_eq!(session.history_bytes(), counted);
    }

    /// 写したクリップも、中身より大きな容量を履歴に持たない。
    #[test]
    fn a_copied_clip_in_the_history_holds_no_spare_capacity() {
        let mut session = Session::demo();
        let (track, scene) = (1.into(), 1.into());
        let commands = [
            Command::SceneAdd {
                name: "S".to_owned(),
            },
            Command::NoteAdd {
                track,
                scene,
                pitch: 60,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            },
            Command::ClipDuplicate { track, scene },
        ];
        for command in &commands {
            session.dispatch(command).expect("edit");
        }
        let entry = session.history.undo.back().expect("entry");
        let [Change::Slot {
            after: Some(copy), ..
        }] = entry.changes.as_slice()
        else {
            panic!("{:?}", entry.changes);
        };
        assert!(matches!(&copy.content, ClipContent::Notes(notes)
            if notes.len() == 5 && notes.capacity() == notes.len()));
    }

    /// まとめた変更は、2 つを続けて適用したのと同じ。まとめられないものは `None`。
    #[test]
    fn two_changes_become_one_only_when_the_one_does_exactly_what_the_two_do() {
        let tempo = |before: f64, after: f64| Change::Tempo { before, after };
        assert_eq!(
            tempo(120.0, 100.0).followed_by(&tempo(100.0, 90.0)),
            Some(tempo(120.0, 90.0))
        );
        assert_eq!(
            tempo(120.0, 100.0).followed_by(&tempo(110.0, 90.0)),
            None,
            "値がつながっていない"
        );
        let length = |scene: usize, before: f64, after: f64| Change::ClipLength {
            track: 1,
            at: ClipAt::Scene(scene),
            before,
            after,
        };
        assert_eq!(
            length(1, 4.0, 8.0).followed_by(&length(1, 8.0, 2.0)),
            Some(length(1, 4.0, 2.0))
        );
        assert_eq!(length(1, 4.0, 8.0).followed_by(&length(2, 8.0, 2.0)), None);
        assert_eq!(length(1, 4.0, 8.0).followed_by(&tempo(8.0, 2.0)), None);
        let param = |param: ParamId, before: f32, after: f32| Change::Param {
            track_id: Host::Track(TrackId::from_raw(1)),
            device_id: DeviceId::from_raw(5),
            param,
            before: before.into(),
            after: after.into(),
        };
        let gain = |before: f32, after: f32| param(ParamId::GainDb, before, after);
        assert_eq!(
            gain(0.0, 4.0).followed_by(&gain(4.0, 5.0)),
            Some(gain(0.0, 5.0))
        );
        assert_eq!(
            gain(0.0, 4.0).followed_by(&param(ParamId::CutoffHz, 4.0, 6.0)),
            None,
            "同じデバイスでも、別のパラメータ"
        );
        assert_eq!(
            gain(0.0, 0.0).followed_by(&gain(-0.0, 1.0)),
            None,
            "0.0 と -0.0 はつながっていない"
        );
        assert_eq!(
            gain(0.0, 4.0).followed_by(&gain(4.0, 4.0)),
            Some(gain(0.0, 4.0)),
            "値を変えなかった変更は、同じパラメータの続きになる"
        );
        assert_eq!(
            gain(0.0, 4.0).followed_by(&param(ParamId::CutoffHz, 4.0, 4.0)),
            None,
            "値を変えなくても、別のパラメータの続きにはならない"
        );
        let other_device = Change::Param {
            track_id: Host::Track(TrackId::from_raw(1)),
            device_id: DeviceId::from_raw(4),
            param: ParamId::GainDb,
            before: 4.0.into(),
            after: 5.0.into(),
        };
        assert_eq!(gain(0.0, 4.0).followed_by(&other_device), None);
    }

    #[test]
    fn a_change_that_does_not_fit_the_project_is_refused_and_changes_nothing() {
        let mut project = Project::demo();
        let before = project.clone();
        let changes = vec![
            Change::Tempo {
                before: 174.0,
                after: 100.0,
            },
            Change::Tempo {
                before: 999.0,
                after: 120.0,
            },
        ];
        let error = apply_all(&changes, &mut project, Direction::Forward).expect_err("mismatch");
        assert!(matches!(error, CommandError::BrokenHistory(_)), "{error}");
        assert_eq!(project, before, "先に適用した変更も戻る");
    }
}
