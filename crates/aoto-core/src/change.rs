//! プロジェクトへの変更 ([`Change`])。履歴が持つのも、コマンドが作るのも、これの並び。
//!
//! 組ごとに 1 つのファイルがあり、その組の変更の当て方・大きさ・まとめ方が、すべてそこにある。変更を足すと、腕の足りないファイルを
//! コンパイラが言う。考え方は [`crate::history`]。

mod assets;
mod checks;
mod clips;
mod devices;
mod find;
mod lfos;
mod lines;
mod mappings;
mod notes;
mod pads;
mod places;
mod racks;
mod scenes;
mod settings;
mod sizes;
mod song;
mod steps;
mod strips;
mod tracks;

use crate::assets::{Asset, AssetSource};
use crate::audio_clip::AudioClip;
use crate::command::CommandError;
use crate::devices::Device;
use crate::envelope::{Automated, Envelope};
use crate::families::families;
use crate::ids::{AssetId, ClipId, DeviceId, Host, MacroId, PadId, SceneId, TrackId};
use crate::launch::{ClipLaunchSettings, LaunchSettings};
use crate::lfo::Lfo;
use crate::mapping::Mapping;
use crate::mixer::{MixParam, Monitor, Switch};
use crate::pads::Pad;
use crate::parameters::{ParamId, ParamValue};
use crate::points::PointsEdit;
use crate::project::{Clip, Note, Project, Scene, Track};
use crate::racks::Rack;
use crate::routing::TrackSend;
use crate::scene_follow::SceneFollow;
use crate::song::{ClipAt, Moved, Placement};
use crate::song_time::SignatureChange;
use crate::time::TempoChange;
use crate::transport::TransportSettings;
use serde::{Deserialize, Serialize};

pub(crate) use checks::check_clip_asset;
pub(crate) use find::{broken, track_by_id};
pub(crate) use lines::line_change;
pub(crate) use places::Places;
#[cfg(test)]
pub(crate) use places::{places_of, Place};
pub(crate) use steps::{apply_all, Reshaped};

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

/// [`Change`] を、組に分けて書く ([`crate::families`])。
macro_rules! changes {
    ($(
        $group:ident {
            $(
                $(#[doc = $doc:tt])*
                $(#[serde($($own:tt)*)])?
                $variant:ident {
                    $(
                        $(#[serde($($serde:tt)*)])?
                        $field:ident: $type:ty
                    ),* $(,)?
                }
            ),* $(,)?
        }
    )*) => {
        /// プロジェクトへの変更 1 つ。逆向きにも適用できるだけの中身を持つ。
        ///
        /// `track` / `device` / `scene` / `note` は 1 始まりの番号で、その変更を適用する時点の並びでの位置。
        /// 足す変更では「足したあとの位置」、消す変更では「消す前の位置」。
        /// `track_id` / `device_id` は ID で、並びが変わっても同じものを指す。
        /// デバイスの変更の `track` / `track_id` は、チェーンの持ち主 ([`Host`]): トラックか、マスター。
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(tag = "type", rename_all = "snake_case")]
        pub(crate) enum Change {
            $($(
                $(#[doc = $doc])*
                $(#[serde($($own)*)])?
                $variant {
                    $(
                        $(#[serde($($serde)*)])?
                        $field: $type,
                    )*
                },
            )*)*
        }

        families! {
            #[expect(
                clippy::enum_variant_names,
                reason = "variant の名前は Change のもの。似た名前を集めたのが組"
            )]
            pub(crate) Change {
                $(borrowed $group { $($variant { $($field: $type,)* })* })*
            }
        }
    };
}

changes! {
    Settings {
        Tempo {
            before: f64,
            after: f64,
        },
        /// 途中のテンポの変化の書き換え。並びを丸ごと、前とあとで持つ。置くコマンドができるまで (#306)、ファイルにも書かず、読みもしない。
        #[serde(skip)]
        Tempos {
            before: Vec<TempoChange>,
            after: Vec<TempoChange>,
        },
        /// 途中の拍子の変化の書き換え。並びを丸ごと、前とあとで持つ。
        Signatures {
            before: Vec<SignatureChange>,
            after: Vec<SignatureChange>,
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
    }
    Tracks {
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
    }
    Devices {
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
        /// ウェーブテーブルの表にする音の書き換え。宛先は、[`Change::Param`] と同じ。
        Table {
            track_id: Host<TrackId>,
            device_id: DeviceId,
            before: Option<AssetId>,
            after: Option<AssetId>,
        },
        /// コンプレッサーの鍵 (`None` なら、自分に入ってくる音) の書き換え。宛先は、[`Change::Param`] と同じ。
        Key {
            track_id: Host<TrackId>,
            device_id: DeviceId,
            before: Option<TrackId>,
            after: Option<TrackId>,
        },
    }
    Pads {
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
    }
    Racks {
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
    }
    Strips {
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
    }
    Scenes {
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
    }
    Clips {
        /// スロットの中身を、丸ごと入れ替える (クリップを置く・消す・置き換える・ノートをすべて消す)。
        /// クリップの移動は、もとのスロットを空にする変更と、移った先に置く変更の 2 つ。
        Slot {
            track: usize,
            scene: usize,
            before: Option<Box<Clip>>,
            after: Option<Box<Clip>>,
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
    }
    Song {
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
    }
    Lines {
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
    }
    Notes {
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
    }
    Assets {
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
    }
    Mappings {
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
        /// MIDI の割り当ての、出どころか範囲の書き換え。ID と先は変わらない。
        MappingChanged {
            mapping: usize,
            before: Box<Mapping>,
            after: Box<Mapping>,
        },
    }
    Lfos {
        /// トラックかマスターの LFO 1 つ (並びの `lfo` 番め、1 始まり): 足す (`before` がない)・消す (`after` がない)・書き換える (ID は変わらない)。
        Lfo {
            track_id: Host<TrackId>,
            lfo: usize,
            before: Option<Box<Lfo>>,
            after: Option<Box<Lfo>>,
        },
    }
}

impl Change {
    /// この変更で、クリップの場所 ([`Places`]) が変わりうるか。
    pub(crate) const fn moves_clips(&self) -> bool {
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
            | Self::Tempos { .. }
            | Self::Signatures { .. }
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
            | Self::Table { .. }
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
    pub(crate) fn apply(
        &self,
        project: &mut Project,
        places: &mut Places,
        direction: Direction,
    ) -> Result<(), CommandError> {
        if self.moves_clips() {
            *places = Places::default();
        }
        match self.family() {
            Family::Settings(own) => own.apply(project, direction),
            Family::Tracks(own) => own.apply(project, direction),
            Family::Devices(own) => own.apply(project, direction),
            Family::Pads(own) => own.apply(project, direction),
            Family::Racks(own) => own.apply(project, direction),
            Family::Strips(own) => own.apply(project, direction),
            Family::Scenes(own) => own.apply(project, direction),
            Family::Clips(own) => own.apply(project, places, direction),
            Family::Song(own) => own.apply(project, direction),
            Family::Lines(own) => own.apply(project, places, direction),
            Family::Notes(own) => own.apply(project, places, direction),
            Family::Assets(own) => own.apply(project, direction),
            Family::Mappings(own) => own.apply(project, direction),
            Family::Lfos(own) => own.apply(project, direction),
        }
    }

    /// ノートの値の書き換えなら、そのノートの番号。
    pub(crate) const fn note_number(&self) -> Option<usize> {
        match self {
            Self::Note { note, .. } => Some(*note),
            _ => None,
        }
    }

    /// 前と後が、保存したバイトまで同じか。当てても当てなくても、同じ状態になる: 段から外してよい。
    ///
    /// `==` は、小数をビットまで見る (`SameBits`)。素の小数と [`ParamValue`] だけは、ここで `same_bits` を呼ぶ。
    pub(crate) fn changes_nothing(&self) -> bool {
        match self.family() {
            Family::Settings(own) => own.changes_nothing(),
            Family::Tracks(own) => own.changes_nothing(),
            Family::Devices(own) => own.changes_nothing(),
            Family::Pads(own) => own.changes_nothing(),
            Family::Racks(own) => own.changes_nothing(),
            Family::Strips(own) => own.changes_nothing(),
            Family::Scenes(own) => own.changes_nothing(),
            Family::Clips(own) => own.changes_nothing(),
            Family::Song(own) => own.changes_nothing(),
            Family::Lines(own) => own.changes_nothing(),
            Family::Notes(own) => own.changes_nothing(),
            Family::Assets(own) => own.changes_nothing(),
            Family::Mappings(own) => own.changes_nothing(),
            Family::Lfos(own) => own.changes_nothing(),
        }
    }

    /// 値の書き換えなら、書き換えたパラメータの集まり (1 ビットが 1 つのパラメータ)。値が変わっていなければ 0。
    /// 足す・消す・入れ替える変更は `None`。
    ///
    /// パラメータの分け方: テンポ・トラックの名前・バイパス・クリップの長さは 1 つずつ。
    /// デバイスのパラメータは、変更が持つ名前で分ける ([`Change::followed_by`] が比べる)。
    /// ノートは「位置 (高さと開始)」「長さ」「強さ」の 3 つ (`note-move` が高さと開始を一緒に動かすので、位置は 1 つに数える)。
    fn touched(&self) -> Option<u16> {
        match self.family() {
            Family::Settings(own) => own.touched(),
            Family::Tracks(own) => own.touched(),
            Family::Devices(own) => own.touched(),
            Family::Pads(own) => own.touched(),
            Family::Racks(own) => own.touched(),
            Family::Strips(own) => own.touched(),
            Family::Scenes(own) => own.touched(),
            Family::Clips(own) => own.touched(),
            Family::Song(own) => own.touched(),
            Family::Lines(own) => own.touched(),
            Family::Notes(own) => own.touched(),
            Family::Assets(own) => own.touched(),
            Family::Mappings(own) => own.touched(),
            Family::Lfos(own) => own.touched(),
        }
    }

    /// この変更のすぐあとに `next` を適用したのと同じ働きをする、1 つの変更。そう言い切れるときだけ `Some`:
    /// どちらも同じ宛先の同じパラメータの書き換えで、この変更のあとの値が `next` のまえの値とビットまで同じとき
    /// (モジュールの説明の「ジェスチャー」)。
    pub(crate) fn followed_by(&self, next: &Self) -> Option<Self> {
        let (mine, theirs) = (self.touched()?, next.touched()?);
        if mine != 0 && theirs != 0 && mine != theirs {
            return None;
        }
        match (self.family(), next.family()) {
            (Family::Settings(own), Family::Settings(next)) => own.followed_by(next),
            (Family::Tracks(own), Family::Tracks(next)) => own.followed_by(next),
            (Family::Devices(own), Family::Devices(next)) => own.followed_by(next),
            (Family::Pads(own), Family::Pads(next)) => own.followed_by(next),
            (Family::Racks(own), Family::Racks(next)) => own.followed_by(next),
            (Family::Strips(own), Family::Strips(next)) => own.followed_by(next),
            (Family::Scenes(own), Family::Scenes(next)) => own.followed_by(next),
            (Family::Clips(own), Family::Clips(next)) => own.followed_by(next),
            (Family::Song(own), Family::Song(next)) => own.followed_by(next),
            (Family::Lines(own), Family::Lines(next)) => own.followed_by(next),
            (Family::Notes(own), Family::Notes(next)) => own.followed_by(next),
            (Family::Lfos(own), Family::Lfos(next)) => own.followed_by(next),
            _ => None,
        }
    }

    /// この変更が占める大きさの見積もり (バイト)。同じ変更なら、いつ数えても同じ数になる。
    ///
    /// 数えるのは中身の大きさ (文字列の長さ、ノートの数) で、確保してある容量ではない
    /// (保存して開き直しても同じ数になるように)。変更を作る側は、中身より大きな容量を持つ値を入れない
    /// (`notes-clear` の「あと」は、容量 0 の空の並び)。
    pub(crate) fn bytes(&self) -> usize {
        let heap = match self.family() {
            Family::Settings(own) => own.heap_bytes(),
            Family::Tracks(own) => own.heap_bytes(),
            Family::Devices(own) => own.heap_bytes(),
            Family::Pads(own) => own.heap_bytes(),
            Family::Racks(own) => own.heap_bytes(),
            Family::Strips(own) => own.heap_bytes(),
            Family::Scenes(own) => own.heap_bytes(),
            Family::Clips(own) => own.heap_bytes(),
            Family::Song(own) => own.heap_bytes(),
            Family::Lines(own) => own.heap_bytes(),
            Family::Notes(own) => own.heap_bytes(),
            Family::Assets(own) => own.heap_bytes(),
            Family::Mappings(own) => own.heap_bytes(),
            Family::Lfos(own) => own.heap_bytes(),
        };
        size_of::<Self>() + heap
    }

    /// この変更で現れる配置。
    pub(crate) fn placements(&self) -> &[Placement] {
        match self {
            Self::Song { added, .. } => added,
            Self::TrackAdded { value, .. } => &value.song,
            _ => &[],
        }
    }

    /// この変更で現れるノート。
    pub(crate) fn notes(&self) -> impl Iterator<Item = &Note> {
        let (track, clip, note) = match self {
            Self::TrackAdded { value, .. } => (Some(value), None, None),
            Self::Slot { after, .. } => (None, after.as_ref(), None),
            Self::NoteAdded { value, .. } => (None, None, Some(value)),
            _ => (None, None, None),
        };
        let placed = match self {
            Self::Song { added, .. } => added.as_slice(),
            _ => &[],
        };
        let clips = track.into_iter().flat_map(|own| own.every_clip());
        let clips = clips.chain(clip.map(|own| &**own));
        let clips = clips.chain(placed.iter().map(|own| &own.clip));
        clips.flat_map(Clip::notes).chain(note)
    }

    /// この変更が (前向きにも逆向きにも) 使うアセットの中身。
    pub(crate) fn assets(&self) -> [Option<&AssetSource>; 2] {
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
            | Self::Table { .. }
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
            | Self::Tempos { .. }
            | Self::Signatures { .. }
            | Self::Transport { .. } => [None, None],
        }
    }
}

/// 変わったパラメータの集まり ([`Change::touched`]) の、`bit` 番め。
const fn bit(differs: bool, bit: u16) -> u16 {
    if differs {
        1 << bit
    } else {
        0
    }
}
