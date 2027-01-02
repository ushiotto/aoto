use serde::{Deserialize, Serialize};

use crate::assets::AssetSource;
use crate::audio_clip::{ClipParam, ClipParamError};
use crate::devices::{ChainError, DeviceKind, LEGACY_CHAIN};
use crate::envelope::{mix_value, EnvelopeError, EnvelopePoint};
use crate::families::families;
use crate::follow::{FollowDeed, FollowUnit};
use crate::ids::{
    AssetId, AssetRef, ChainPlace, ClipRef, DeviceRef, HostRef, LfoRef, LineHomeRef, MacroRef,
    MappingRef, NoteRef, PadRef, ParamHome, PlacementRef, RackChainRef, RackRef, Revision,
    SceneRef, TrackId, TrackRef,
};
use crate::launch::{EmptySlots, LaunchMode, LaunchQuantize};
use crate::lfo::{LfoError, LfoRate, LfoShape, LfoStart};
use crate::mapping::{MapSource, MapTargetRef};
use crate::mixer::{MixError, MixParam, Monitor};
use crate::note_transform::NoteTransform;
use crate::notes::{NewNote, NotesRef, QuantizeGrid};
use crate::overrides::{macro_share, ResumeScope};
use crate::pads::PadError;
use crate::parameters::{ParamError, ParamId, ParamValue};
use crate::placements::PlacementsRef;
use crate::project::Location;
use crate::racks::RackError;
use crate::routing::{RoutingError, TrackRole};
use crate::scene_follow::{SceneDeed, SceneFollowUnit};
use crate::song::MAX_PARTS;
use crate::target::{EnvelopeTargetRef, LineTargetRef};
use crate::transport::SongPosition;
use crate::value_error::ValueError;
use crate::warp::{WarpError, WarpScale};

/// 組 1 つの行き先。
macro_rules! family_route {
    (edit $group:ident { $($variant:ident { $($field:ident,)* })* }) => {
        impl<'a> Routed<'a> for family::$group<'a> {
            fn route(self, command: &'a Command) -> Route<'a> {
                Route::Edit(command)
            }
        }
    };
    (runtime $group:ident { $($variant:ident { $($field:ident,)* })* }) => {
        impl<'a> Routed<'a> for family::$group<'a> {
            fn route(self, _command: &'a Command) -> Route<'a> {
                Route::Runtime(match self {
                    $(Self::$variant { $($field),* } => RuntimeCommand::$variant { $($field: *$field),* },)*
                })
            }
        }
    };
    (history $group:ident { $($variant:ident {})* }) => {
        impl<'a> Routed<'a> for family::$group {
            fn route(self, _command: &'a Command) -> Route<'a> {
                match self {
                    $(Self::$variant {} => Route::$variant,)*
                }
            }
        }
    };
}

/// `Command` を、組に分けて書く。できる `Command` は、組のない 1 つの enum (JSON も型も、組を知らない)。
///
/// 組の前の語が、その組のコマンドの性質 ([`CommandClass`])。`edit` は [`crate::Project::plan`] が変更の並びにする編集、`runtime` は
/// [`crate::Runtime`] が適用する再生、`history` は Undo と Redo。性質の違うコマンドは、別の組に書く。
///
/// 組からは、借用の enum ([`Family`]) も作る。`Command` のすべてを受ける `match` を、組ごとのファイルに分けて、足し忘れた場所を
/// コンパイラに言わせるため。
///
/// CLI も、組を使う: clap の derive は、enum 1 つのサブコマンドを、すべて 1 つの関数の中で組み立てる。最適化しないビルドでは、
/// その関数のスタックが variant 1 つにつき 25 KB ほど増え、まとめて 1 つだと、スレッドの 2 MB に届いた。組ごとに関数を分ければ、
/// 使うのは、いちばん大きい組のぶんで済む。サブコマンドの順は、書いた順のまま。
macro_rules! commands {
    ($(
        $class:ident $group:ident {
            $(
                $(#[doc = $doc:tt])*
                $variant:ident $({
                    $(
                        $(#[doc = $about:tt])*
                        $(#[serde($($serde:tt)*)])?
                        $(#[cfg_attr(feature = "ts", $($ts:tt)*)])?
                        $(#[cfg_attr(feature = "cli", $($cli:tt)*)])?
                        $field:ident: $type:ty
                    ),* $(,)?
                })?
            ),* $(,)?
        }
    )*) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        #[serde(tag = "type", rename_all = "snake_case")]
        pub enum Command {
            $($(
                $(#[doc = $doc])*
                $variant $({
                    $(
                        $(#[doc = $about])*
                        $(#[serde($($serde)*)])?
                        $(#[cfg_attr(feature = "ts", $($ts)*)])?
                        $field: $type,
                    )*
                })?,
            )*)*
        }

        families! {
            pub Command {
                $($class $group { $($variant { $($($field: $type,)*)? })* })*
            }
        }

        $(family_route! {
            $class $group { $($variant { $($($field,)*)? })* }
        })*

        impl Command {
            /// このコマンドの行き先。組の性質 (`edit`・`runtime`・`history`) で決まる。
            pub(crate) fn route(&self) -> Route<'_> {
                match self.family() {
                    $(Family::$group(group) => group.route(self),)*
                }
            }
        }

        #[cfg(feature = "cli")]
        #[expect(
            clippy::enum_variant_names,
            reason = "variant の名前は Command のもの。似た名前を集めたのが組"
        )]
        mod cli {
            use super::*;

            $(
                #[derive(clap::Subcommand)]
                enum $group {
                    $(
                        $(#[doc = $doc])*
                        $variant $({
                            $(
                                $(#[doc = $about])*
                                $(#[$($cli)*])?
                                $field: $type,
                            )*
                        })?,
                    )*
                }

                impl From<$group> for Command {
                    fn from(group: $group) -> Self {
                        match group {
                            $($group::$variant $({ $($field),* })? => Self::$variant $({ $($field),* })?,)*
                        }
                    }
                }
            )*

            impl clap::FromArgMatches for Command {
                fn from_arg_matches(matches: &clap::ArgMatches) -> Result<Self, clap::Error> {
                    Self::from_arg_matches_mut(&mut matches.clone())
                }

                fn from_arg_matches_mut(matches: &mut clap::ArgMatches) -> Result<Self, clap::Error> {
                    let name = matches.subcommand_name().unwrap_or_default().to_owned();
                    $(
                        if <$group as clap::Subcommand>::has_subcommand(&name) {
                            return $group::from_arg_matches_mut(matches).map(Self::from);
                        }
                    )*
                    Err(clap::Error::raw(
                        clap::error::ErrorKind::InvalidSubcommand,
                        format!("the subcommand '{name}' wasn't recognized"),
                    ))
                }

                fn update_from_arg_matches(&mut self, matches: &clap::ArgMatches) -> Result<(), clap::Error> {
                    *self = Self::from_arg_matches(matches)?;
                    Ok(())
                }
            }

            impl clap::Subcommand for Command {
                fn augment_subcommands(command: clap::Command) -> clap::Command {
                    $(let command = <$group as clap::Subcommand>::augment_subcommands(command);)*
                    command
                }

                fn augment_subcommands_for_update(command: clap::Command) -> clap::Command {
                    Self::augment_subcommands(command)
                }

                fn has_subcommand(name: &str) -> bool {
                    $(<$group as clap::Subcommand>::has_subcommand(name))||*
                }
            }
        }
    };
}

// 状態を変える唯一の手段。プロジェクトを変える「編集」と、再生の状態だけを変える「再生」がある (`Command::class`)。
// 対象 (track / scene / note) は、1 始まりの番号か ID で指す (`crate::ids`)。
// CLI では `3` が番号、`id:17` が ID。クリップを指す scene には `clip:17` (クリップの ID) も書ける。
// ここに variant を足すと CLI のサブコマンドにも自動で現れる
// (`aoto-cli` が `clap::Subcommand` として flatten している)。編集なら `edit`、再生なら `runtime` の、近い組に足す (`commands!`)。
// doc コメントにすると CLI の --help 冒頭に出てしまうので通常コメントにしている。
commands! {
    edit Tracks {
        /// トラックを末尾に追加する。名前は 255 バイトまでで、制御文字は使えない (トラック・シーン・クリップで同じ)
        TrackAdd { name: String },
        /// オーディオのクリップを鳴らすトラックを末尾に追加する。音源はなく、ノートのクリップは置けない (ノートは track-add のトラックに)
        AudioTrackAdd { name: String },
        /// リターンを末尾に追加する (センドを受け取るトラック。クリップはなく、出力はいつもマスター。12 本まで)
        ReturnAdd { name: String },
        /// グループを末尾に追加する (中に入れたトラックの出力を集めるトラック。クリップはない)
        GroupAdd { name: String },
        /// トラックの出力をグループに入れる。group を省くとマスターに戻す。グループもグループに入れられる (8 段まで)。リターンは入れられない
        TrackSetOutput {
            track: TrackRef,
            group: Option<TrackRef>,
        },
        /// トラック・グループ・リターンからリターン to へのセンドの量を dB で設定する (範囲は track-set-mix の `volume_db` と同じ)。なければ、ストリップのあとから送るセンドを作る。輪になる送り方は断る
        SendSet {
            track: TrackRef,
            to: TrackRef,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            level_db: f32,
        },
        /// センドを、ストリップ (音量・パン・ミュート) の前から送る (true) / あとから送る (false)。前から送るセンドは、ミュートしても鳴る
        SendSetPre {
            track: TrackRef,
            to: TrackRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            pre: bool,
        },
        /// センドを消す
        SendRemove { track: TrackRef, to: TrackRef },
        /// トラックを削除する。グループなら中身ごと消す (中身を残すには、先に track-set-output で外へ出す)。リターンなら、そこへのセンドも消す。鍵にしていたコンプレッサーは、自分に入ってくる音を鍵にする。鳴っている音は、余韻も残さず、すぐ切れる
        TrackRemove { track: TrackRef },
        /// トラック名を変える (255 バイトまで)
        TrackRename { track: TrackRef, name: String },
        /// トラックを position (動かしたあとの位置。1 始まり) へ動かす。グループなら中身ごと動き、離れて並んでいた中身も、そこで 1 つながりになる (position は、その先頭のものの位置)。
        /// 場所を変えるだけで、音も行き先も変わらない: グループに入れる・出すのは track-set-output。鳴っているものは、そのまま鳴り続ける
        TrackMove { track: TrackRef, position: usize },
        /// トラックを、すぐうしろに複製する。グループなら中身ごと。デバイスと値、クリップ、曲に置いたもの、曲の線、センド、鍵も写し、写したものどうしは写しを指す。
        /// アームとモニターは切ってあり、MIDI の割り当てと、ほかのトラックからのセンド・鍵は写さない。曲が鳴っていれば、写しも、曲に置いたものを一緒に鳴らす
        TrackDuplicate { track: TrackRef },
    }
    edit Devices {
        /// トラックかマスター (track に master と書く) のチェーンにデバイスを挿す。position は挿したあとの位置 (1 始まり。末尾の次まで)。scale・chord・arpeggiator は音源の前だけ、ほかは音源のうしろだけに置ける。リターン・グループ・マスターには音源がなく、scale・chord・arpeggiator は置けない。マスターのチェーンは、マスターの音量のあと: 最後に置いたリミッターは、出力を天井に収める (メトロノームのクリックは、そのあとで足す)
        DeviceInsert {
            track: HostRef,
            position: usize,
            kind: DeviceKind,
            /// 置く先のラックのチェーン (RACK.CHAIN。`1.2`、`id:30.id:31`)。position は、そのチェーンの範囲の中。省くと、ラックの外
            #[serde(
                default,
                skip_serializing_if = "Option::is_none",
                deserialize_with = "ChainPlace::given"
            )]
            #[cfg_attr(feature = "ts", ts(optional))]
            #[cfg_attr(feature = "cli", arg(long, value_name = "RACK.CHAIN"))]
            chain: Option<ChainPlace>,
        },
        /// チェーンからデバイスを抜く。device はチェーンの中の番号 (1 始まり) か id:<n>。音源は抜けない
        DeviceRemove { track: HostRef, device: DeviceRef },
        /// チェーンの中でデバイスを動かす。position は動かしたあとの位置 (末尾まで。音源は越えられない)。エンジンの状態はデバイスについていく
        DeviceMove {
            track: HostRef,
            device: DeviceRef,
            position: usize,
            /// 置く先のラックのチェーン (RACK.CHAIN。`1.2`、`id:30.id:31`) か、ラックの外へ出す `none`。position は、その先の範囲の中。省くと、
            /// いまいるチェーンのまま (その外の位置は断る)
            #[serde(
                default,
                skip_serializing_if = "Option::is_none",
                deserialize_with = "ChainPlace::given"
            )]
            #[cfg_attr(feature = "ts", ts(optional))]
            #[cfg_attr(feature = "cli", arg(long, value_name = "RACK.CHAIN"))]
            chain: Option<ChainPlace>,
        },
        /// デバイスをバイパスする (true) / 戻す (false)。音は、5 ms かけてつなぐ (デバイスの遅れは、バイパスしても変わらない)
        DeviceSetBypass {
            track: HostRef,
            device: DeviceRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            bypassed: bool,
        },
        /// デバイスかドラムのパッドの、パラメータを設定する。device は、チェーンの中の番号 (1 始まり) か id:<n>。パッドなら `pad:3` か `pad:id:41`
        /// (`smp_*` と `pad_*` のパラメータがある。パッドの一覧は show の tracks の pads)。パラメータの一覧と範囲は、このコマンドの --help と `aoto show` の parameters
        DeviceSetParam {
            track: HostRef,
            device: ParamHome,
            param: ParamId,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            value: ParamValue,
        },
        /// コンプレッサーの鍵 (大きさを測る音) を、トラック・リターン・グループ source にする。省くと、自分に入ってくる音。測るのは source のチェーンを出たところで、音量・ミュート・ソロは効かない。輪になる鍵は断る。マスターのコンプレッサーも鍵を取れるが、マスターは鍵にできない
        DeviceSetKey {
            track: HostRef,
            device: DeviceRef,
            source: Option<TrackRef>,
        },
    }
    edit Mixing {
        /// トラックのチャンネルストリップの値 (音量・パン) を設定する。値の一覧と範囲は、このコマンドの --help と `aoto show` の `mix_parameters`
        TrackSetMix {
            track: TrackRef,
            param: MixParam,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            value: f32,
        },
        /// トラックをミュートする (true) / 戻す (false)。同じトラックでは、ミュートがソロに勝つ
        TrackSetMute {
            track: TrackRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            muted: bool,
        },
        /// トラックをソロにする (true) / 戻す (false)。ソロが 1 本でもあれば、ソロのものを通る音だけが聞こえる (グループのソロは中身ごと。リターンは、トラックのソロでは黙らない)
        TrackSetSolo {
            track: TrackRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            soloed: bool,
        },
        /// トラックをオフにする (true) / 戻す (false)。計算を減らすためのもの: ミュートと違って、チェーンの計算もしない。出ていく音は、どれも 5 ミリ秒で止まる:
        /// ストリップの前からのセンドも、ほかのトラックのコンプレッサーを動かす鍵も (そのダッキングは止まる)。グループなら、中身もすべて。
        /// クリップとシーンと曲は音のないまま進み、戻すと、いまの位置から、余韻のない状態で鳴り始める
        TrackSetOff {
            track: TrackRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            off: bool,
        },
        /// トラックを録音の対象にする (true) / 戻す (false)。音源のあるトラックでは、入れてあるあいだ、MIDI の入力から弾いた音が鳴る。
        /// 何本でも入れられる (どれも鳴る)。外すと、弾いて鳴っている音は離れる。オーディオトラックでは、入力の録音 (`record-start`) の行き先になり、
        /// 弾いた音は届かない。リターンとグループにはない
        TrackSetArm {
            track: TrackRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            armed: bool,
        },
        /// オーディオトラックで、入力の音を聞くかを選ぶ (モニター)。`off` は聞かない。`auto` は、録音の対象にしてあって
        /// (track-set-arm)、このトラックのクリップが鳴っていないあいだだけ。`in` はいつでも。選ぶだけでは、マイクは開かない:
        /// 聞き始めるのは `monitor-listen true` で、アプリを起動するたび・ファイルを開くたびに頼む。録る音は変わらない
        TrackSetMonitor { track: TrackRef, monitor: Monitor },
        /// マスターの音量を dB で設定する (範囲は track-set-mix の `volume_db` と同じ)。マスターのデバイス (device-insert master ...) の前で効く
        MasterSetVolume {
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            volume_db: f32,
        },
    }
    runtime TrackStops {
        /// トラックの再生を、次の境界で止める (エフェクトの余韻は、聞こえなくなるまで鳴る。境界は launch-set-quantize。再生のコマンド。Undo の対象外で、プロジェクトファイルには実行できない)
        TrackStop { track: TrackRef },
        /// トラックの再生を、境界を待たずに止める (エフェクトの余韻は、聞こえなくなるまで鳴る)。待っている起動も取り消す (再生のコマンド)
        TrackStopNow { track: TrackRef },
    }
    edit TrackSamples {
        /// トラックの音源をサンプラーにして、asset の音を鳴らす (アセットの足し方は asset-import)
        TrackSetSample { track: TrackRef, asset: AssetRef },
        /// トラックのサンプラーのサンプルを外す (サンプラーのまま、鳴らなくなる)
        TrackClearSample { track: TrackRef },
        /// トラックの音源をウェーブテーブルにして、asset の音を表にする (表の選択は own になる)。2,048 フレームずつを 1 周期の波形にし、256 周期まで。
        /// 2,048 フレームより短いファイルは、全体で 1 周期 (16 フレームから)。ほかの長さは断る。ステレオは左右の平均。直流は周期ごとに除く (直流だけの周期は無音)
        TrackSetTable { track: TrackRef, asset: AssetRef },
        /// トラックのウェーブテーブルの表にした音を外す (表の選択が own のままなら、鳴らなくなる)
        TrackClearTable { track: TrackRef },
    }
    edit Pads {
        /// ドラムのパッドを足して、トラックの音源をドラムにする。note を弾くと asset の音を鳴らす (アセットの足し方は asset-import。省くと、音のないパッド)。
        /// 前に作ったパッドが残っていれば、一緒に戻る。1 トラックに 64 枚まで
        PadAdd {
            track: TrackRef,
            /// 鳴らすノート番号 (0 から 127)
            note: u8,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[cfg_attr(feature = "ts", ts(optional))]
            asset: Option<AssetRef>,
            /// 鳴る強さの下の端 (1 から 127)。省くと 1
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[cfg_attr(feature = "ts", ts(optional))]
            #[cfg_attr(feature = "cli", arg(long))]
            low: Option<u8>,
            /// 鳴る強さの上の端 (1 から 127)。省くと 127。同じノートに、強さの重ならないパッドを、いくつでも並べられる
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[cfg_attr(feature = "ts", ts(optional))]
            #[cfg_attr(feature = "cli", arg(long))]
            high: Option<u8>,
            /// 名前。省くと、音の名前 (音もなければ空)
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[cfg_attr(feature = "ts", ts(optional))]
            #[cfg_attr(feature = "cli", arg(long))]
            name: Option<String>,
        },
        /// ドラムのパッドを消す。音声ファイルは残る。pad は番号 (1 始まり。ノートの順、同じノートなら弱いほうから) か id:<n>。一覧は show の tracks の pads
        PadRemove { track: TrackRef, pad: PadRef },
        /// トラックのパッドを、すべて消す。音声ファイルは残る
        PadsClear { track: TrackRef },
        /// ドラムのパッドの名前を変える
        PadRename {
            track: TrackRef,
            pad: PadRef,
            name: String,
        },
        /// ドラムのパッドを鳴らすノートと、強さの範囲を変える。音の高さは変わらない。番号は変わることがある (ID は変わらない)
        PadSetKeys {
            track: TrackRef,
            pad: PadRef,
            /// 鳴らすノート番号 (0 から 127)
            note: u8,
            /// 鳴る強さの下の端 (1 から 127)。省くと、いまのまま
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[cfg_attr(feature = "ts", ts(optional))]
            #[cfg_attr(feature = "cli", arg(long))]
            low: Option<u8>,
            /// 鳴る強さの上の端 (1 から 127)。省くと、いまのまま
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[cfg_attr(feature = "ts", ts(optional))]
            #[cfg_attr(feature = "cli", arg(long))]
            high: Option<u8>,
        },
        /// ドラムのパッドの音を asset にする。省くと、音を外す
        PadSetSample {
            track: TrackRef,
            pad: PadRef,
            asset: Option<AssetRef>,
        },
        /// ドラムのパッドの音を、音源のすぐうしろのラックの、チェーン 1 本だけに入れる。chain はそのラックの中の番号 (1 始まり) か id:<n>。
        /// 省くと、名指しをやめる。名指しされた 2 本め以降のチェーンは、名指ししたパッドだけを聞く。名指しのないパッドは、残りのチェーンすべてに入る。
        /// ラックの前にエフェクトを挿すと、どのパッドも、いつもどおりチェーン全体を通る (名指しは残る)
        PadSetChain {
            track: TrackRef,
            pad: PadRef,
            chain: Option<RackChainRef>,
        },
    }
    edit SceneAdds {
        /// シーンを末尾に追加する (255 バイトまで)
        SceneAdd { name: String },
    }
    runtime SceneLaunches {
        /// シーンを、次の境界で起動する (その行にクリップがないトラックの扱いは launch-set-empty-slots。再生のコマンド)
        SceneLaunch { scene: SceneRef },
    }
    edit ClipContents {
        /// スロットにクリップを置く (既存のクリップは置き換え)。名前は 255 バイトまで
        ClipSet {
            track: TrackRef,
            scene: SceneRef,
            name: String,
        },
        /// 空いているスロットに、アセットの音を鳴らすクリップを置く (audio-track-add のトラックだけ)。はじめは、音の全体を、もとの速さで 1 度鳴らす。
        /// クリップの長さは、いまのテンポで音が収まる整数の拍 (はみ出しが 0.02 拍に満たなければ切り捨てる。上限は 16384 拍で、それより長い音は途中で頭へ戻る。
        /// 音の終わりが切れるクリップは、結果の `cut_clips` に出る。直すのは clip-set-length)。名前を省くと、アセットの名前
        ClipSetAudio {
            track: TrackRef,
            scene: SceneRef,
            asset: AssetRef,
            name: Option<String>,
        },
        /// オーディオクリップの、鳴らす区間を設定する (ファイルのフレーム。start は範囲の中、end は範囲の外)
        ClipSetRegion {
            track: TrackRef,
            scene: ClipRef,
            #[cfg_attr(feature = "ts", ts(type = "number"))]
            start: u64,
            #[cfg_attr(feature = "ts", ts(type = "number"))]
            end: u64,
        },
        /// オーディオクリップが、クリップの頭で鳴り始めるフレームを設定する (区間の外なら、区間の頭から鳴る)
        ClipSetStart {
            track: TrackRef,
            scene: ClipRef,
            #[cfg_attr(feature = "ts", ts(type = "number"))]
            frame: u64,
        },
        /// オーディオクリップの、くり返す範囲を設定する (ファイルのフレーム。区間からはみ出したところは、くり返さない)
        ClipSetLoop {
            track: TrackRef,
            scene: ClipRef,
            #[cfg_attr(feature = "ts", ts(type = "number"))]
            start: u64,
            #[cfg_attr(feature = "ts", ts(type = "number"))]
            end: u64,
        },
        /// オーディオクリップの音をくり返す (true) / 1 度だけ鳴らす (false)。どちらでも、クリップの頭に戻るたびに鳴り直す
        ClipSetLoopEnabled {
            track: TrackRef,
            scene: ClipRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            enabled: bool,
        },
        /// オーディオクリップの値 (音量・高さ・フェード) を設定する。値の一覧と範囲は、このコマンドの --help と `aoto show` の `clip_parameters`
        ClipSetSound {
            track: TrackRef,
            scene: ClipRef,
            param: ClipParam,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            value: f32,
        },
    }
    edit Warping {
        /// オーディオクリップの音を、曲のテンポに合わせて伸び縮みさせる (true) / もとの速さで鳴らす (false)。入れると、高さ (transpose と fine) を変えても
        /// 長さは変わらない。入れる前に、もとのテンポを決める (clip-set-warp-tempo か clip-set-warp-bars。拍は、音から自動では見つけない)。切っても、マーカーは残る。
        /// やり方は 1 つ (beats) で、ドラムとループに向く。長く伸びる和音には濁りがのり、低い和音や倍音の多いパッドでは、-20 dB ほどのざらつきが聞こえることがある。
        /// 46 半音より高く移調すると、55 ms より詰まった打音のあいだは、無音になることがある
        ClipSetWarp {
            track: TrackRef,
            scene: ClipRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            enabled: bool,
        },
        /// オーディオクリップの、もとのテンポを BPM で決める。はじめて決めたときは、鳴らす区間の頭を拍 0 として、ワープを入れる。もう決めてあれば、
        /// 最初のマーカーを動かさずに、ほかのマーカーの拍を同じ割合で伸び縮みさせる (入れるか切るかは、そのまま)
        ClipSetWarpTempo {
            track: TrackRef,
            scene: ClipRef,
            bpm: f64,
        },
        /// オーディオクリップの、もとのテンポを「鳴らす区間は、いまの拍子で bars 小節」から決める。マーカーの扱いは clip-set-warp-tempo と同じ。
        /// クリップの長さは変わらない (変えるのは clip-set-length)
        ClipSetWarpBars {
            track: TrackRef,
            scene: ClipRef,
            bars: f64,
        },
        /// オーディオクリップの、もとのテンポを 2 倍 (double) か半分 (halve) にする (拍を倍・半分に読み違えたとき)
        ClipScaleWarp {
            track: TrackRef,
            scene: ClipRef,
            by: WarpScale,
        },
        /// ワープのマーカーを足す: 音の frame フレームめを、beat 拍めに合わせる。拍を省くと、いまそこに来ている拍 (進み方は変わらない)。
        /// 拍は、音の中の拍で、クリップの頭 (clip-set-start) を動かしても変わらない
        WarpMarkerAdd {
            track: TrackRef,
            scene: ClipRef,
            #[cfg_attr(feature = "ts", ts(type = "number"))]
            frame: u64,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            beat: Option<f64>,
        },
        /// ワープのマーカーを動かす。marker は番号 (1 始まり、音の中の順)。隣のマーカーは越えられず、ほかのマーカーは動かない
        WarpMarkerMove {
            track: TrackRef,
            scene: ClipRef,
            marker: usize,
            #[cfg_attr(feature = "ts", ts(type = "number"))]
            frame: u64,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            beat: f64,
        },
        /// ワープのマーカーを 1 つ消す。2 つより少なくはできない
        WarpMarkerRemove {
            track: TrackRef,
            scene: ClipRef,
            marker: usize,
        },
    }
    edit Scenes {
        /// 空のシーンを、並びの position (挿したあとの位置。1 始まり。末尾の次まで) に挿す
        SceneInsert { position: usize, name: String },
        /// シーンの名前を変える (255 バイトまで)
        SceneRename { scene: SceneRef, name: String },
        /// シーンを、その行のクリップごと消す。鳴っているクリップは止まる。それを名指しするフォローアクションは「何もしない」になり、
        /// シーンとそのスロットの MIDI の割り当ても消える。曲に置いたものは残る
        SceneRemove { scene: SceneRef },
        /// シーンを、その行のクリップごと position (動かしたあとの位置。末尾まで) へ動かす。鳴っているものは、そのまま鳴り続ける。
        /// フォローアクションの「次」や「前」は、動かしたあとの並びで選ぶ
        SceneMove { scene: SceneRef, position: usize },
        /// シーンを、すぐ下に、その行のクリップごと複製する。クリップとノートの ID は新しくなり、自分を名指しするフォローアクションは、
        /// 写しでは写しを指す。MIDI の割り当ては写さない
        SceneDuplicate { scene: SceneRef },
        /// 起動したシーンが決めた長さだけ鳴ったあとに、行ごとすること (フォローアクション) を決める。<count> <unit> ごとに A か B を、重みで選んで行う。
        /// することは nothing (続ける)、again (頭から)、stop (すべて止める)、next、previous、first、last、any、other か、シーン (番号か id:<n>)。
        /// next〜other は、クリップが 1 つでもある行の、途切れない並びの中で選ぶ。同じときに、クリップのフォローアクションより先に効く
        SceneSetFollow {
            scene: SceneRef,
            /// 間隔 (1〜1024)
            count: u16,
            #[cfg_attr(feature = "cli", arg(value_enum))]
            unit: SceneFollowUnit,
            /// A: すること
            a: SceneDeed<SceneRef>,
            /// A を選ぶ重み (0〜100)
            #[cfg_attr(feature = "cli", arg(default_value_t = 100))]
            chance_a: u8,
            /// B: すること
            #[cfg_attr(feature = "cli", arg(default_value = "nothing"))]
            b: SceneDeed<SceneRef>,
            /// B を選ぶ重み (0〜100)
            #[cfg_attr(feature = "cli", arg(default_value_t = 0))]
            chance_b: u8,
        },
        /// シーンのフォローアクションをなくす (鳴り続ける)
        SceneClearFollow { scene: SceneRef },
    }
    edit ClipPlaces {
        /// スロットを空にする
        ClipClear { track: TrackRef, scene: ClipRef },
        /// クリップを、空いているスロット (行き先のトラックとシーン) へ移す。クリップの ID は変わらない。同じ種類のトラックにだけ移せる。
        /// 同じトラックの中なら、鳴っていても鳴り続け、クリップを名指しするフォローアクションもついていく。
        /// 別のトラックへ移すと、鳴っていれば止まり、トラックをまたぐ名指しは「何もしない」になる。MIDI の割り当ては、もとのスロットに残る
        ClipMove {
            track: TrackRef,
            scene: ClipRef,
            to_track: TrackRef,
            to_scene: SceneRef,
        },
        /// クリップを、空いているスロット (行き先のトラックとシーン) へ写す。クリップとノートの ID は新しくなり、起動・フォローアクション・音の設定は同じになる。
        /// 自分を名指しするフォローアクションは、写しでは写しを指す。オーディオクリップの写しは、同じアセットを使う (ファイルは増えない)
        ClipCopy {
            track: TrackRef,
            scene: ClipRef,
            to_track: TrackRef,
            to_scene: SceneRef,
        },
        /// クリップを、同じトラックの、すぐ下からかぞえて最初の空いているスロットへ写す。なければ断る (シーンは足さない)
        ClipDuplicate { track: TrackRef, scene: ClipRef },
        /// クリップの長さを拍数で設定する (はみ出すノートは削除)
        ClipSetLength {
            track: TrackRef,
            scene: ClipRef,
            beats: f64,
        },
    }
    edit Envelopes {
        /// クリップが鳴っているあいだ、トラックの値 1 つを時間で動かす (エンベロープ)。もうあれば、丸ごと置き換える。
        /// target は `device_param/<デバイス>/<パラメータ>`、`track_mix/volume_db`、`track_mix/pan`、`send_level/<リターン>` (どれも、このトラックのもの)。
        /// 点は <拍>:<値> か <拍>:<値>:hold で、値はつまみと同じ単位。次の点まで、線で動くか、hold なら動かない (選択肢と整数は hold だけ)。
        /// 線は曲げられる: <拍>:<値>:<曲がり> (-1 から 1)。曲がりは、時間ではなく、線の見た目のこと: 正なら、上がる線でも下がる線でも、まっすぐより上を通る。
        /// 1 と -1 がいちばん急で、0 はまっすぐ (`linear` と同じ)。
        /// 例: `envelope-set 1 2 device_param/4/cutoff_hz 0:200:0.5 3.5:8000 3.75:400:hold`
        ///
        /// scene を `song` にすると、クリップではなく、曲の時間に沿った線になる (拍は曲の頭から。リターンとグループにも、track に master と書いてマスターにも書ける):
        /// `envelope-set 2 song track_mix/volume_db 0:-60 16:0`。曲の時間のものなので、配置を動かしても、線は動かない。
        /// 同じ先に、鳴っているクリップの線があれば、そちらが動かす。トラックが曲を鳴らしているあいだだけ動かし (リターンとグループは、いつも)、
        /// 曲を止めれば、止めた拍の値のまま。マスターで動かせるのは、音量 (`track_mix/volume_db`) と、デバイスのパラメータ。
        /// 例: `envelope-set master song track_mix/volume_db 0:0 64:-60`
        ///
        /// target を `macro/<ラック>.<マクロ>` (`macro/1.2` か `macro/id:30`) にすると、1 本の線が、そのマクロの先のすべてを、それぞれの範囲で動かす。
        /// 値はマクロの位置 (0 から 1)。同じクリップか曲に先の線があれば、そこだけは、その線が動かす。例: `envelope-set 1 song macro/1.2 0:0 16:1`
        EnvelopeSet {
            track: HostRef,
            scene: LineHomeRef,
            target: LineTargetRef,
            /// 点 (拍の順)。1 つは要る
            points: Vec<EnvelopePoint>,
        },
        /// エンベロープを 1 つ消す。値は、つまみの値に戻る。scene は、曲の時間の線なら `song`
        EnvelopeClear {
            track: HostRef,
            scene: LineHomeRef,
            target: LineTargetRef,
        },
        /// エンベロープに点を足す。同じ拍に点があれば置き換え、エンベロープがなければ作る。scene は、曲の時間の線なら `song`
        EnvelopeSetPoint {
            track: HostRef,
            scene: LineHomeRef,
            target: LineTargetRef,
            point: EnvelopePoint,
        },
        /// エンベロープの点を動かす。point は番号 (1 始まり、拍の順)。ほかの点を越えると、番号が替わる。次の点までの動き方は変わらない。scene は、曲の時間の線なら `song`
        EnvelopeMovePoint {
            track: HostRef,
            scene: LineHomeRef,
            target: LineTargetRef,
            point: usize,
            beat: f64,
            #[cfg_attr(feature = "cli", arg(allow_hyphen_values = true))]
            value: ParamValue,
        },
        /// エンベロープの点を 1 つ消す。最後の 1 つは消せない (envelope-clear を使う)。scene は、曲の時間の線なら `song`
        EnvelopeRemovePoint {
            track: HostRef,
            scene: LineHomeRef,
            target: LineTargetRef,
            point: usize,
        },
    }
    runtime EnvelopeHands {
        /// つまみの動きを、鳴っているクリップのエンベロープに書くかどうか。初めは書かない (true / false)。文書を開くと、また書かなくなる。
        /// マクロを回した動きは、マクロの線 1 本になる。それでは聞こえたとおりにならない先 (もう自分の線がある、マクロの位置からずれていた、じかにも動かした) だけは、自分の線になる。
        /// 書いているところと、書いたマクロと、書かなかった理由は show の playhead.writing。手は、スピーカーから聞こえた音に合わせて動くので、線は、聞こえるまでの
        /// 遅れ (音声の設定のバッファと、デバイスの出力の遅れと、先読みするデバイスのぶん) だけ、うしろにずれる。直さない。
        /// 演奏を曲に録っているあいだは、これが行き先を決める: true なら、起動したクリップの鳴っているトラックの値はクリップに、ほかは曲の線に。false なら、どれも曲の線に
        EnvelopeArm {
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            armed: bool,
        },
        /// 手で上書きした値を、エンベロープに戻す。TRACK だけならそのトラックのすべて、何も書かなければ、どれも戻す。上書きは show の playhead.overrides
        EnvelopeResume {
            #[cfg_attr(feature = "cli", command(flatten))]
            scope: ResumeScope,
        },
    }
    edit Notes {
        /// クリップにノートを足す。pitch は MIDI ノート番号、start / length は拍
        NoteAdd {
            track: TrackRef,
            scene: ClipRef,
            pitch: u8,
            start: f64,
            length: f64,
            #[serde(default = "default_velocity")]
            #[cfg_attr(feature = "cli", arg(default_value_t = 100))]
            velocity: u8,
        },
        /// クリップのノートを 1 つ消す。note はクリップ内の番号 (1 始まり、`show` の並び順) か id:<n>
        NoteRemove {
            track: TrackRef,
            scene: ClipRef,
            note: NoteRef,
        },
        /// ノートを動かす。pitch と start は移動先 (番号は変わらない)
        NoteMove {
            track: TrackRef,
            scene: ClipRef,
            note: NoteRef,
            pitch: u8,
            start: f64,
        },
        /// ノートの長さを拍数で設定する
        NoteSetLength {
            track: TrackRef,
            scene: ClipRef,
            note: NoteRef,
            length: f64,
        },
        /// ノートの強さ (velocity、1-127) を設定する
        NoteSetVelocity {
            track: TrackRef,
            scene: ClipRef,
            note: NoteRef,
            velocity: u8,
        },
        /// クリップのノートをすべて消す
        NotesClear { track: TrackRef, scene: ClipRef },
    }
    edit SeveralNotes {
        /// いくつものノートを、同じだけ動かす。notes は番号か id:<n> をコンマで並べたもの、または all。1 つでもクリップの外か 0-127 の外に出るなら、
        /// 全体を断る (端で止めると、ノートどうしの間隔が変わる)。例: `notes-move 1 2 1,3,id:17 --beats 0.5 --pitch -12`
        NotesMove {
            track: TrackRef,
            scene: ClipRef,
            notes: NotesRef,
            /// 始まりの差 (拍)
            #[serde(default)]
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true, default_value_t = 0.0))]
            beats: f64,
            /// 高さの差 (半音)
            #[serde(default)]
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true, default_value_t = 0))]
            pitch: i16,
        },
        /// いくつものノートの長さを、同じ拍数だけ変える。1 つでも 0 以下になるなら、全体を断る
        NotesStretch {
            track: TrackRef,
            scene: ClipRef,
            notes: NotesRef,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            beats: f64,
        },
        /// いくつものノートの強さを、同じだけ変える。1 つでも 1-127 の外に出るなら、全体を断る
        NotesVelocity {
            track: TrackRef,
            scene: ClipRef,
            notes: NotesRef,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            by: i16,
        },
        /// いくつものノートを消す
        NotesRemove {
            track: TrackRef,
            scene: ClipRef,
            notes: NotesRef,
        },
        /// いくつものノートの写しを、同じクリップの、同じだけずらしたところに足す (新しい ID で、並びの末尾に)。クリップは伸ばさない:
        /// 1 つでも入りきらないなら、全体を断る。例: `notes-copy 1 clip:17 all --beats 4`
        NotesCopy {
            track: TrackRef,
            scene: ClipRef,
            notes: NotesRef,
            /// 始まりの差 (拍)
            #[serde(default)]
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true, default_value_t = 0.0))]
            beats: f64,
            /// 高さの差 (半音)
            #[serde(default)]
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true, default_value_t = 0))]
            pitch: i16,
        },
        /// いくつものノートを、書いた順に足す。ノートは `<音程>:<始まり>:<長さ>[:<強さ>]`。例: `notes-add 1 2 60:0:0.5:100 62:0.5:0.5`
        NotesAdd {
            track: TrackRef,
            scene: ClipRef,
            /// ノート。1 つは要る
            notes: Vec<NewNote>,
        },
        /// いくつものノートの始まりを、格子に寄せる (3 連符の格子は 1/8t など)。クリップの終わりから先の線には寄せず、中の最後の線に置く
        NotesQuantize {
            track: TrackRef,
            scene: ClipRef,
            notes: NotesRef,
            #[cfg_attr(feature = "cli", arg(value_enum))]
            grid: QuantizeGrid,
            /// どれだけ寄せるか (0-1)。1 で格子の上、0 で何も動かない
            #[serde(default = "whole_amount")]
            #[cfg_attr(feature = "cli", arg(long, default_value_t = 1.0))]
            amount: f64,
            /// 終わりも格子に寄せる (始まりの次の線より前にはしない)
            #[serde(default)]
            #[cfg_attr(feature = "cli", arg(long))]
            ends: bool,
        },
        /// いくつものノートの形を変える: 時間を 2 倍 (double)・半分 (halve) にする、前後を逆にする (reverse)、上下に返す (invert)。軸は、
        /// 選んだノートの、いちばん前の始まりと、前後の端と、いちばん高い音と低い音。1 つでもクリップの外へ出るなら、全体を断る。
        /// 例: `notes-transform 1 2 all reverse`
        NotesTransform {
            track: TrackRef,
            scene: ClipRef,
            notes: NotesRef,
            #[cfg_attr(feature = "cli", arg(value_enum))]
            how: NoteTransform,
        },
    }
    runtime ClipLaunches {
        /// クリップを、次の境界で頭から再生する。toggle のクリップは、鳴っていれば止める。止まっていれば再生も始まり、
        /// ほかのトラックの曲の配置も鳴る (曲に戻すのは arrange-return。再生のコマンド。Undo の対象外で、プロジェクトファイルには実行できない)
        ClipLaunch { track: TrackRef, scene: ClipRef },
    }
    edit Launching {
        /// 起動と停止が待つ境界を設定する (クリップごとの設定がなければ、これに従う)
        LaunchSetQuantize {
            #[cfg_attr(feature = "cli", arg(value_enum))]
            quantize: LaunchQuantize,
        },
        /// シーンを起動したとき、その行にクリップがないトラックを止める (stop) か、そのまま続ける (leave) か
        LaunchSetEmptySlots {
            #[cfg_attr(feature = "cli", arg(value_enum))]
            empty_slots: EmptySlots,
        },
        /// 鳴っているクリップをもう一度起動したとき、頭から鳴らし直す (trigger) か、止める (toggle) か
        ClipSetLaunchMode {
            track: TrackRef,
            scene: ClipRef,
            #[cfg_attr(feature = "cli", arg(value_enum))]
            mode: LaunchMode,
        },
        /// クリップの起動が待つ境界を設定する。省くと、プロジェクトの設定 (launch-set-quantize) に従う
        ClipSetLaunchQuantize {
            track: TrackRef,
            scene: ClipRef,
            #[cfg_attr(feature = "cli", arg(value_enum))]
            quantize: Option<LaunchQuantize>,
        },
        /// クリップが決めた長さだけ鳴ったあとにすること (フォローアクション) を決める。<count> <unit> ごとに A か B を、重みで選んで行う。
        /// することは nothing (続ける)、again (頭から)、stop、next、previous、first、last、any、other か、同じトラックのクリップ
        /// (シーンの番号、id:<n>、clip:<n>)。next〜other は、空きスロットをはさまずに続いているクリップの中で選ぶ
        ClipSetFollow {
            track: TrackRef,
            scene: ClipRef,
            /// 間隔 (1〜1024)
            count: u16,
            #[cfg_attr(feature = "cli", arg(value_enum))]
            unit: FollowUnit,
            /// A: すること
            a: FollowDeed<ClipRef>,
            /// A を選ぶ重み (0〜100)
            #[cfg_attr(feature = "cli", arg(default_value_t = 100))]
            chance_a: u8,
            /// B: すること
            #[cfg_attr(feature = "cli", arg(default_value = "nothing"))]
            b: FollowDeed<ClipRef>,
            /// B を選ぶ重み (0〜100)
            #[cfg_attr(feature = "cli", arg(default_value_t = 0))]
            chance_b: u8,
        },
        /// クリップのフォローアクションをなくす (鳴り続ける)
        ClipClearFollow { track: TrackRef, scene: ClipRef },
    }
    runtime FollowSeeds {
        /// フォローアクションの選び方の種を決める。同じ種なら、同じ起動はいつも同じ順に進む (再生のコマンド。保存されない)
        FollowSetSeed { seed: u32 },
    }
    edit Assets {
        /// 曲の頭のテンポを BPM で設定する。途中の変化は動かない (tempo-change-set)
        TempoSet { bpm: f64 },
        /// 音声ファイルへの参照を足す。足すのは参照だけ (ファイルを調べて写し、参照を足すまでをするのは asset-import)
        AssetAdd {
            #[cfg_attr(feature = "cli", command(flatten))]
            source: Box<AssetSource>,
        },
        /// 音声ファイルへの参照を消す (ファイルは消さない。使われているものは消せない)
        AssetRemove { asset: AssetRef },
        /// 参照の中身を別のファイルに替える (ID は変わらない。ファイルを調べて写すところからするのは asset-locate --replace)
        AssetReplace {
            asset: AssetRef,
            #[cfg_attr(feature = "cli", command(flatten))]
            source: Box<AssetSource>,
        },
    }
    edit Timeline {
        /// 曲の頭の拍子を設定する (分子は 1〜64、分母は 64 までの 2 のべき)。小節は曲の頭から数え直す。途中の変化は動かない
        TimeSignatureSet { numerator: u8, denominator: u8 },
        /// 曲の途中で拍子を変える: at から先の拍子を決める (そこに変化があれば、置き換える)。at からは、新しい小節。小節の途中に置くと、
        /// 前の小節はそこで短く終わり、結果の `short_bars` がその小節の番号と長さを言う。曲の頭は time-signature-set
        SignatureChangeSet {
            at: SongPosition,
            numerator: u8,
            denominator: u8,
        },
        /// 途中の拍子の変化を消す。そこからは、前の拍子が続く
        SignatureChangeRemove { at: SongPosition },
        /// 途中の拍子の変化を、別の位置へ動かす (ほかの変化の上には動かせない)
        SignatureChangeMove {
            from: SongPosition,
            to: SongPosition,
        },
        /// 曲の途中でテンポを変える: at から先のテンポを決める (そこに変化があれば、置き換える)。その場で変わり、なめらかには移らない。となりの変化と
        /// 曲の頭からは、1/16 拍より離す。スロットのクリップは、曲の頭のテンポのまま。曲の頭は tempo-set
        TempoChangeSet { at: SongPosition, bpm: f64 },
        /// 途中のテンポの変化を消す。そこからは、前のテンポが続く
        TempoChangeRemove { at: SongPosition },
        /// 途中のテンポの変化を、別の位置へ動かす (ほかの変化から 1/16 拍より近くには動かせない)
        TempoChangeMove {
            from: SongPosition,
            to: SongPosition,
        },
        /// ループの範囲を設定する。位置は `<小節>:<拍>[:<tick>]` (1 始まり) か、曲の頭からの拍 (0 が頭)。end は範囲の外
        LoopSet {
            start: SongPosition,
            end: SongPosition,
        },
        /// ループを入れる (true) / 切る (false)
        LoopSetEnabled {
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            enabled: bool,
        },
        /// パンチの範囲を設定する (録音が使う)。書き方は loop-set と同じ。start は範囲の中、end は範囲の外
        PunchSet {
            start: SongPosition,
            end: SongPosition,
        },
        /// パンチを入れる (true) / 切る (false)
        PunchSetEnabled {
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            enabled: bool,
        },
        /// メトロノームを入れる (true) / 切る (false)。切ってあるあいだは、音に何も足さない。拍の音は、マスターのデバイスとメーターのあとで
        /// 足す: マスターのリミッターの天井も、拍の音には効かない
        MetronomeSetEnabled {
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            enabled: bool,
        },
        /// メトロノームの音量を dB で設定する (-60〜6)
        MetronomeSetLevel {
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            db: f64,
        },
        /// カウントインの小節数を設定する (0 で切、4 まで)。transport-start の前に、その小節数ぶんメトロノームだけが鳴る
        /// (メトロノームを切っていても)。クリックは、マスターのデバイスのあとで足す: リミッターの天井は効かない
        CountInSet { bars: u8 },
    }
    runtime Transport {
        /// 再生を始める。再生中なら、いまの位置から鳴らし直す。起動も停止もしていないトラックは、曲の配置を鳴らす (再生のコマンド。Undo の対象外で、プロジェクトファイルには実行できない)
        TransportStart,
        /// 再生を止める (ノートをすべて離す。エフェクトの余韻は、聞こえなくなるまで鳴る。再生位置はその場に残る)。止まっているときは、再生位置を頭に戻す (再生のコマンド)
        TransportStop,
        /// 止まっていれば再生を始め (transport-start と同じ)、再生中なら止める (transport-stop と同じ)。どちらにするかは、
        /// 実行するときの状態で決まる (再生のコマンド)
        TransportToggle,
        /// 再生位置を移す。位置は `<小節>:<拍>[:<tick>]` (1 始まり) か、曲の頭からの拍 (0 が頭) (再生のコマンド)
        TransportSeek { position: SongPosition },
    }
    edit SeveralPlacements {
        /// 曲のいくつもの配置を、同じだけ動かす。placements は clip:<n> をコンマで並べたもの、または all (トラックは書かない)。選んだものどうしは
        /// 切り合わず、下にあるほかの配置だけが切られる。1 つでも曲の頭より前か、置けないトラックに出るなら、全体を断る。
        /// 例: `placements-move clip:17,clip:21 --beats 4 --tracks -1`。曲の時間の線 (envelope-set の scene が `song` のもの) は動かない
        PlacementsMove {
            placements: PlacementsRef,
            /// 始まりの差 (拍)
            #[serde(default)]
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true, default_value_t = 0.0))]
            beats: f64,
            /// トラックの差。クリップを置けるトラックだけを数える (リターンとグループは数えない)。下が正
            #[serde(default)]
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true, default_value_t = 0))]
            tracks: i32,
        },
        /// 曲のいくつもの配置の写しを、同じだけずらしたところに置く。クリップとノートの ID は新しくなり、長さと offset は同じ。もとは残るが、
        /// 写しの下になるところは切られる。例: `placements-copy all --beats 32`。曲の時間の線 (envelope-set の scene が `song` のもの) は写さない
        PlacementsCopy {
            placements: PlacementsRef,
            /// 始まりの差 (拍)
            #[serde(default)]
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true, default_value_t = 0.0))]
            beats: f64,
            /// トラックの差。クリップを置けるトラックだけを数える (リターンとグループは数えない)。下が正
            #[serde(default)]
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true, default_value_t = 0))]
            tracks: i32,
        },
        /// 曲のいくつもの配置を消す
        PlacementsRemove { placements: PlacementsRef },
    }
    edit Song {
        /// スロットのクリップの写しを、同じトラックの曲 (SONG) の start に置く。クリップとノートの ID は新しくなり、起動の設定は写さない。
        /// 長さを省くとクリップ 1 周ぶん。長ければ、クリップがくり返す。下にある配置は切られる (真ん中なら 2 つに分かれ、覆われれば消える)
        ArrangeAdd {
            track: TrackRef,
            scene: ClipRef,
            start: SongPosition,
            /// 長さ (拍)。省くと、クリップ 1 周ぶん
            #[cfg_attr(feature = "cli", arg(long))]
            length: Option<f64>,
        },
        /// 曲の配置を消す。placement は、始まりの順の番号 (1 始まり) か clip:<n>。一覧は show の tracks の song
        ArrangeRemove {
            track: TrackRef,
            placement: PlacementRef,
        },
        /// 曲の配置を start へ動かす (中身と長さは同じ)。先のトラックは、同じ種類のクリップを置けるもの。下にある配置は切られる。
        /// 曲の時間の線 (envelope-set の scene が `song` のもの) は動かない
        ArrangeMove {
            track: TrackRef,
            placement: PlacementRef,
            start: SongPosition,
            /// 先のトラック。省くと、同じトラック
            #[cfg_attr(feature = "cli", arg(long))]
            to_track: Option<TrackRef>,
        },
        /// 曲の配置の両端を動かす。中身は、曲の上で動かない (左へ延ばせば、前の周が鳴る)。延ばした下にある配置は切られる
        ArrangeTrim {
            track: TrackRef,
            placement: PlacementRef,
            start: SongPosition,
            end: SongPosition,
        },
        /// 曲の配置を at で 2 つに分ける。左はもとの ID のまま、右は新しい ID になる。どちらも、分ける前と同じところを鳴らす
        ArrangeSplit {
            track: TrackRef,
            placement: PlacementRef,
            at: SongPosition,
        },
        /// 曲の配置の写しを at に置く (省くと、もとのすぐ後ろ)。クリップとノートの ID は新しくなり、長さと offset は同じ。
        /// 下にある配置は切られる (at がもとの中なら、もとも)。曲の時間の線 (envelope-set の scene が `song` のもの) と、途中の拍子の変化は写さない
        ArrangeDuplicate {
            track: TrackRef,
            placement: PlacementRef,
            /// 置くところ。省くと、もとのすぐ後ろ
            #[cfg_attr(feature = "cli", arg(long))]
            at: Option<SongPosition>,
        },
        /// 曲の配置の中身をずらす: 始まりで、クリップの頭から何拍進んでいるか (show の song の offset)。足すのではなく、その値にする。
        /// 始まりと終わりは動かない
        ArrangeOffset {
            track: TrackRef,
            placement: PlacementRef,
            beats: f64,
        },
        /// 曲の、音の配置の両端のフェードの長さ (拍) を決める。0 ならなし。くり返すクリップでも、配置の全体に 1 度だけ効き、周ごとには
        /// 効かない。大きさはまっすぐ変わり (真ん中が -6 dB)、エフェクトの前にかかる。2 つの和は、配置の長さまで。ノートの配置には付けられない
        ArrangeFade {
            track: TrackRef,
            placement: PlacementRef,
            /// 始まりのフェード (拍)。省くと、いまのまま
            #[cfg_attr(feature = "cli", arg(long))]
            fade_in: Option<f64>,
            /// 終わりのフェード (拍)。省くと、いまのまま
            #[cfg_attr(feature = "cli", arg(long))]
            fade_out: Option<f64>,
        },
        /// 曲の at に、length 拍の時間を入れる。すべてのトラックで、そこから後ろの配置と、曲の時間の線 (リターン・グループ・マスターも) が、
        /// いっぺんに後ろへ動く。掛かる配置は、そこで分かれる。空いたところの線は、手前の値を保つ。ループとパンチも動く (入れた時間と同じ範囲なら、
        /// その上に残る)。拍子の変化も動き、入れた時間は手前の拍子で続く。1 つでも曲の終わりを越えるなら、全体を断る
        ArrangeInsertTime { at: SongPosition, length: f64 },
        /// 曲の start から end の手前までの時間を抜く。すべてのトラックで、そのあいだの配置と線の点が消え、後ろのものが前へ詰まる。掛かる配置は、
        /// 外のところだけが残る。線は、左右の値のまま、継ぎ目で段になる。ループとパンチも動く (1/4 拍より短くなるなら、そのまま)。
        /// そのあいだの拍子の変化も消えるが、後ろのものの拍子は変わらない。
        /// そのために継ぎ目に変化が残ったときは、小節は、継ぎ目から数え直す
        ArrangeDeleteTime {
            start: SongPosition,
            end: SongPosition,
        },
        /// シーンの行のクリップすべての写しを、曲の start に同じ長さで置く。短いクリップはくり返し、長いクリップは途中まで。
        /// 下にある配置は切られる。行にクリップがないトラックの曲は、--rests を付けなければそのまま
        ArrangeScene {
            scene: SceneRef,
            start: SongPosition,
            /// 長さ (拍)。省くと、行でいちばん長いクリップ 1 周ぶんを、小節に切り上げた長さ
            #[cfg_attr(feature = "cli", arg(long))]
            length: Option<f64>,
            /// 行にクリップがないトラックの、その範囲を空ける。クリップが 1 つもない行も、--length と一緒なら休みとして置ける
            #[cfg_attr(feature = "cli", arg(long))]
            rests: bool,
        },
    }
    runtime ArrangeReturns {
        /// トラックを曲に戻す: 起動したクリップや「止めた」をやめて、曲の配置を、いまの位置から鳴らす。トラックを省くと、すべて。
        /// 次の境界で (境界は launch-set-quantize。止まっていれば、すぐ。再生は始めない)。手で上書きした値も、エンベロープに戻る
        /// (リターンとグループの値は、すべてを戻したときに、すぐ。トラックを 1 つ書いたときは、手のまま)
        /// (再生のコマンド。Undo の対象外で、プロジェクトファイルには実行できない)
        ArrangeReturn {
            track: Option<TrackRef>,
            /// 境界を待たない。待っている起動も取り消す
            #[cfg_attr(feature = "cli", arg(long))]
            now: bool,
        },
    }
    edit Racks {
        /// 隣り合うエフェクト first から last までを、1 本のチェーンのラックにする (音は変わらない)。番号は show の devices。ノートのデバイスと音源、
        /// 鍵のあるコンプレッサー、もうラックの中にあるものは入れられない。1 つのチェーンに 4 つまで
        RackGroup {
            track: HostRef,
            first: DeviceRef,
            last: DeviceRef,
        },
        /// ラックをほどく。デバイスは、同じ場所に残る。音が変わらないとき (チェーンが 1 本で、0 dB で、ミュートしていない) だけできる。
        /// マクロを動かす線は、先ごとの線に書き出される (クリップか曲の線が上限を超えるなら、断る)
        RackUngroup { track: HostRef, rack: RackRef },
        /// ラックを、中のデバイスごと消す。rack は前からの番号 (1 始まり) か id:<n>。一覧は show の racks
        RackRemove { track: HostRef, rack: RackRef },
        /// ラックを、中のデバイス・チェーン・マクロごと、チェーンの中で動かす。position は、動かしたあとの、ラックのいちばん前のデバイスの位置 (device-move と同じく
        /// 1 始まり。末尾は、デバイスの数 - ラックの中の数 + 1)。ほかのラックの中と、音源の前には置けない。ID は変わらないので、MIDI の割り当て・LFO・エンベロープは残る
        RackMove {
            track: HostRef,
            rack: RackRef,
            position: usize,
        },
        /// ラックの末尾に、空のチェーンを足す。ミュートして足す: 空のチェーンは入った音をそのまま通すので、開いていると元の音が重なって
        /// 大きくなる。聞くには rack-chain-set-mute で false にする。1 つのラックに 4 本まで
        RackChainAdd {
            track: HostRef,
            rack: RackRef,
            /// チェーンの名前。省くと、なし
            name: Option<String>,
        },
        /// ラックのチェーンを、中のデバイスと値・名前・音量ごと、同じラックの、すぐうしろに複製する。マクロの先も写すので、同じつまみで両方が動く。
        /// ミュートして足す: 同じ 2 本が鳴ると、6 dB 大きくなる。聞くには rack-chain-set-mute で false にする。エンベロープ・LFO・MIDI の割り当ては、
        /// もとのチェーンに残る (数は、結果の `stayed_targets`)。1 つのラックに 4 本まで
        RackChainDuplicate {
            track: HostRef,
            rack: RackRef,
            chain: RackChainRef,
        },
        /// ラックのチェーンを、中のデバイスごと消す。最後の 1 本と、デバイスのある最後のチェーンは消せない (rack-remove がラックごと消す)
        RackChainRemove {
            track: HostRef,
            rack: RackRef,
            chain: RackChainRef,
        },
        /// ラックのチェーンの名前を変える (255 バイトまで)
        RackChainRename {
            track: HostRef,
            rack: RackRef,
            chain: RackChainRef,
            name: String,
        },
        /// ラックのチェーンの音量 (dB。-70 から 6)。エンベロープや LFO で動かしたいなら、チェーンに gain のデバイスを入れて、それを動かす
        RackChainSetGain {
            track: HostRef,
            rack: RackRef,
            chain: RackChainRef,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            gain_db: f32,
        },
        /// ラックをまるごとバイパスする (true) / 戻す (false)。入った音が、そのまま出る。中のデバイスのバイパスと、チェーンの音量・ミュートは、
        /// 書いてあるまま残り、戻せば、もとどおり効く。音は、5 ms かけてつなぐ (ラックの遅れは、バイパスしても変わらない)。中の余韻は消え、
        /// 戻しても鳴らない
        RackSetBypass {
            track: HostRef,
            rack: RackRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            bypassed: bool,
        },
        /// ラックのチェーンをミュートする (true) / 戻す (false)。ミュートしても、チェーンの中の先読みの遅れは、ラックに残る (戻したとき、
        /// 曲の時刻が動かないように)
        RackChainSetMute {
            track: HostRef,
            rack: RackRef,
            chain: RackChainRef,
            #[cfg_attr(feature = "cli", arg(action = clap::ArgAction::Set))]
            muted: bool,
        },
    }
    edit Macros {
        /// ラックに、先のないマクロを足す。マクロは、ラックの中のパラメータ 8 つまでを、それぞれの範囲で、1 つのつまみから回すもの
        /// (先は macro-map で足す)。1 つのラックに 8 つまで。一覧は show の racks の macros
        MacroAdd {
            track: HostRef,
            rack: RackRef,
            /// マクロの名前。省くと、なし
            name: Option<String>,
        },
        /// マクロを消す。先の値は、いまのまま。macro は `<ラック>.<マクロ>` (`1.2`。どちらも前からの番号か id:<n>) か、マクロの id:<n>
        MacroRemove { track: HostRef, r#macro: MacroRef },
        /// マクロの名前を変える (255 バイトまで)
        MacroRename {
            track: HostRef,
            r#macro: MacroRef,
            name: String,
        },
        /// マクロの先に、同じラックの中のデバイスのパラメータを足す。もう先なら、範囲を替える。先になれるのは、エンベロープで線を引けるもの。
        /// 1 つのパラメータを回すマクロは 1 つまで。値は変えない: はじめの先を足すと、つまみの位置が、その値のところに合う
        MacroMap {
            track: HostRef,
            r#macro: MacroRef,
            device: DeviceRef,
            param: ParamId,
            /// マクロが 0 のときの値 (単位はパラメータのもの。to より大きければ逆向き)。省くと、いまの範囲のまま。新しい先なら、いちばん小さい値
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true))]
            from: Option<f32>,
            /// マクロが 1 のときの値。省くと、いまの範囲のまま。新しい先なら、いちばん大きい値
            #[cfg_attr(feature = "cli", arg(long, allow_negative_numbers = true))]
            to: Option<f32>,
        },
        /// マクロの先を 1 つ外す。値は、いまのまま
        MacroUnmap {
            track: HostRef,
            r#macro: MacroRef,
            device: DeviceRef,
            param: ParamId,
        },
        /// マクロを回す。value は、つまみの位置 (0 から 1)。先の値は、どれも、それぞれの範囲のその位置になる (device-set-param で 1 つずつ
        /// 回したのと同じ。前に先を直に回していても、マクロの位置に合う)
        MacroSet {
            track: HostRef,
            r#macro: MacroRef,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            value: f32,
        },
    }
    edit Lfos {
        /// トラックかマスターに LFO を足す。動かす先は、まだない (lfo-set-depth で足す)。どの種類のトラックにも足せる。
        /// マスターの LFO が動かせるのは、マスターの音量と、マスターのデバイスの値。
        /// rate は、1 周の拍数 (`4`、`0.25`。0.0625 から 256) か、1 秒に回る数 (`0.5hz`。0.01hz から 20hz)。
        /// 拍なら、位相は曲の位置だけで決まる (頭出しとループの折り返しで、曲と一緒に跳ぶ。曲のループが 1 周より短いと、折り返すたびに跳ぶ)。
        /// hz なら、再生を始めてから鳴らした長さだけで決まる (始めるたびに、周の頭から)。どちらも、止めているあいだは止まる
        LfoAdd {
            track: HostRef,
            #[cfg_attr(feature = "cli", arg(value_enum))]
            shape: LfoShape,
            rate: LfoRate,
        },
        /// LFO を消す。動かしていた値は、もとの値に戻る。一覧は show の tracks と master の lfos
        LfoRemove { track: HostRef, lfo: LfoRef },
        /// LFO の形を替える。値の飛ぶところ (`square`、`saw`、`sample_hold`) も、つまみを動かしたときより速くは動かない (端から端まで、その値の傾斜の時間)
        LfoSetShape {
            track: HostRef,
            lfo: LfoRef,
            #[cfg_attr(feature = "cli", arg(value_enum))]
            shape: LfoShape,
        },
        /// LFO の速さを替える。書き方は lfo-add と同じ
        LfoSetRate {
            track: HostRef,
            lfo: LfoRef,
            rate: LfoRate,
        },
        /// LFO の周を、どこから数えるかを決める。`track` は曲の時計から (どのノートも同じ値を聞く)、`note` はノート 1 つずつの頭から
        /// (あとから弾いたノートは、自分の頭から揺れる)。`note` で動かせるのは、鳴っている音にも効く音源の値だけ (FM の `fm_ratio`・`fm_fine`・`fm_index`、
        /// ウェーブテーブルの `wt_position`・`wt_warp`、アナログの `an_width`・`an_cutoff_hz`・`an_resonance`)。ほかを動かしている LFO と、マスターの LFO は断る。
        /// `sample_hold` の並びは、どのノートでも頭から同じ。例: `lfo-set-start 1 1 note`
        LfoSetStart {
            track: HostRef,
            lfo: LfoRef,
            #[cfg_attr(feature = "cli", arg(value_enum))]
            start: LfoStart,
        },
        /// LFO を、周のどこから始めるかを決める (1 周を 1 とした割合。0 から 1)
        LfoSetPhase {
            track: HostRef,
            lfo: LfoRef,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            phase: f32,
        },
        /// `sample_hold` の値を決める種を替える。同じ種なら、同じ周でいつも同じ値
        LfoSetSeed {
            track: HostRef,
            lfo: LfoRef,
            seed: u32,
        },
        /// LFO が target を動かす量を決める。まだ動かしていなければ、足す。target の書き方は envelope-set と同じ (線の引ける値だけ。マクロは指せない)。
        /// depth は、つまみの端から端までを 1 とした割合 (-1 から 1。負なら逆向き)。もとの値 (手の上書き、なければエンベロープ、なければ
        /// つまみ) に足し、全部の LFO を足してから範囲に収める。つまみの値もエンベロープも変わらない。例: `lfo-set-depth 1 1 device_param/4/cutoff_hz 0.2`
        LfoSetDepth {
            track: HostRef,
            lfo: LfoRef,
            target: EnvelopeTargetRef,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            depth: f32,
        },
        /// LFO が target を動かすのをやめる
        LfoClearTarget {
            track: HostRef,
            lfo: LfoRef,
            target: EnvelopeTargetRef,
        },
    }
    edit Mappings {
        /// MIDI のつまみ・パッド source を target に割り当てる。source は `<チャンネル>/cc/<番号>` か `<チャンネル>/note/<番号>` (うしろに `/<入力の id>` で、その入力だけ)。
        /// 値の先なら、機器の送り方に合わせて、`cc` の代わりに `cc14` (2 つの CC で送る 14 bit の位置。番号は上の 7 bit の 0 から 31)、
        /// `cc-twos`・`cc-sign`・`cc-offset` (回した量で送るつまみ。1 つ戻すと、127・65・63 を送るもの) も書ける。midi-learn が作るのは、いつも `cc`。
        /// target は `device_param/<track>/<device>/<param>`、`track_mix/<track>/<volume_db か pan>`、`send_level/<track>/<to>`、`master_volume`、`clip_launch/<track>/<scene>`、`scene_launch/<scene>`、`track_stop/<track>`、`play_stop`、`transport_start`、`transport_stop`、`track_arm/<track>`、`track_mute/<track>`、`track_solo/<track>`、`track_off/<track>`、`macro/<track>/<rack>.<macro>` (ラックのマクロ。回すと macro-set と同じ)。
        /// `clip_launch` はスロットの割り当て: クリップを差し替えれば新しいクリップを鳴らし、空ならトラックを止める。
        /// 値は、動かせる範囲のすべてになる (狭めるのは mapping-set-range)。ノートは操作にだけ割り当てられる
        MappingAdd {
            source: MapSource,
            target: MapTargetRef,
        },
        /// 割り当ての出どころ (つまみ・パッド) を替える。書き方は mapping-add と同じ
        MappingSetSource {
            mapping: MappingRef,
            source: MapSource,
        },
        /// 値の割り当ての範囲を決める。from が 0、to が 127 のときの値 (from のほうが大きければ逆向き)。単位は先のもの。選択肢は番号 (1 始まり)
        MappingSetRange {
            mapping: MappingRef,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            from: f32,
            #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
            to: f32,
        },
        /// 割り当てを消す。一覧は show の mappings
        MappingRemove { mapping: MappingRef },
    }
    history History {
        /// 直前の変更を取り消す
        Undo,
        /// 取り消した変更をやり直す
        Redo,
    }
}

pub(crate) const fn default_velocity() -> u8 {
    100
}

const fn whole_amount() -> f64 {
    1.0
}

/// コマンドが何を変えるか。どの variant も、どちらか一方に決まっている ([`Command::class`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandClass {
    /// プロジェクト (文書) を変える。Undo で戻せて、プロジェクトの revision が進み、保存していない変更になる。
    /// `Undo` / `Redo` もここに入る (プロジェクトを前後の状態に替える)。
    Edit,
    /// 再生の状態 ([`crate::Runtime`]) だけを変える。Undo の履歴に残らず、プロジェクトの revision も進まず、
    /// 保存していない変更にもならない。進むのは再生の revision ([`crate::Runtime::revision`])。
    Runtime,
}

/// 再生のコマンド ([`CommandClass::Runtime`]) の中身。[`crate::Runtime`] が適用する。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum RuntimeCommand {
    TrackStop { track: TrackRef },
    TrackStopNow { track: TrackRef },
    ArrangeReturn { track: Option<TrackRef>, now: bool },
    SceneLaunch { scene: SceneRef },
    ClipLaunch { track: TrackRef, scene: ClipRef },
    TransportStart,
    TransportStop,
    TransportToggle,
    TransportSeek { position: SongPosition },
    FollowSetSeed { seed: u32 },
    EnvelopeArm { armed: bool },
    EnvelopeResume { scope: ResumeScope },
}

/// コマンドの行き先。[`crate::Session::dispatch`] は、これで処理を分ける。
pub(crate) enum Route<'a> {
    /// [`crate::Project::plan`] が変更の並びにする編集。
    Edit(&'a Command),
    Undo,
    Redo,
    Runtime(RuntimeCommand),
}

/// 組の行き先 (`family_route!` が書く)。
trait Routed<'a> {
    /// `command` は、この組を貸しているコマンド。
    fn route(self, command: &'a Command) -> Route<'a>;
}

impl Command {
    /// `param` を、新しいトラックのチェーン ([`LEGACY_CHAIN`]) でそれを持つデバイスに書くコマンド
    /// (音量なら 5 番めのデバイス)。チェーンを並べ替えていないトラックの音作りを、手短に書くためのもの。
    #[must_use]
    pub fn tune(track: impl Into<HostRef>, param: ParamId, value: impl Into<ParamValue>) -> Self {
        let chain = LEGACY_CHAIN.iter();
        let home = chain.zip(1..).find(|(kind, _)| **kind == param.device());
        Self::DeviceSetParam {
            track: track.into(),
            device: home.map_or(0, |(_, position)| position).into(),
            param,
            value: value.into(),
        }
    }

    /// つまみ 1 つの値を変えるコマンドか (デバイスのパラメータ、ストリップ、センドの量、マスターの音量、マクロ)。
    #[must_use]
    pub const fn turns_a_knob(&self) -> bool {
        matches!(
            self,
            Self::DeviceSetParam { .. }
                | Self::TrackSetMix { .. }
                | Self::SendSet { .. }
                | Self::MasterSetVolume { .. }
                | Self::MacroSet { .. }
        )
    }

    /// つまみを動かすコマンドの、途中の値 (`HandMove`) として、`value` が通るか。同じコマンドが取る値と、いつも同じ。値だけで決まるので、
    /// 手のない (線を書かない) マスターのつまみも、先のないマクロも、ほかと同じく断る。つまみを動かさないコマンドなら、何も確かめない。
    ///
    /// # Errors
    ///
    /// そのつまみが取れない値のとき。
    pub fn check_move(&self, value: ParamValue) -> Result<(), CommandError> {
        match self {
            Self::DeviceSetParam { param, .. } => Ok(param.descriptor().check(value)?),
            Self::TrackSetMix { param, .. } => mix_value(*param, value).map(drop),
            Self::SendSet { .. } | Self::MasterSetVolume { .. } => {
                mix_value(MixParam::VolumeDb, value).map(drop)
            }
            Self::MacroSet { .. } => macro_share(value).map(drop),
            _ => Ok(()),
        }
    }

    /// 編集 (プロジェクトを変える) か、再生 (再生の状態だけを変える) か。
    #[must_use]
    pub fn class(&self) -> CommandClass {
        match self.route() {
            Route::Edit(_) | Route::Undo | Route::Redo => CommandClass::Edit,
            Route::Runtime(_) => CommandClass::Runtime,
        }
    }
}

/// 使い切ったもの ([`CommandError::Exhausted`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Supply {
    #[error("ids")]
    Ids,
    #[error("revisions")]
    Revisions,
    #[error("history positions")]
    HistoryPositions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum CommandError {
    #[error("track {0} does not exist")]
    NoSuchTrack(TrackRef),
    #[error("scene {0} does not exist")]
    NoSuchScene(SceneRef),
    #[error("track {track} has no clip {clip}")]
    NoSuchClip { track: TrackRef, clip: ClipRef },
    #[error("track {track} has no placement {placement} in the song")]
    NoSuchPlacement {
        track: TrackRef,
        placement: PlacementRef,
    },
    /// スロットのクリップにしかできない操作 (起動、起動の設定、スロットの間の移動) を、曲の上のクリップにした。何も変えていない。
    #[error(
        "{clip} of track {track} is in the song, not in a slot: it cannot be launched or moved between slots \
         (use arrange-move, arrange-remove)"
    )]
    InTheSong { track: TrackRef, clip: ClipRef },
    /// まとめて直す配置を、1 つも書いていない。何も変えていない。
    #[error("no placements were named: name at least one")]
    NoPlacementsNamed,
    /// `all` と書いたが、曲に配置がない。何も変えていない。
    #[error("the song is empty, so there is nothing to edit")]
    EmptySong,
    /// 同じ配置を 2 度書いた。何も変えていない。
    #[error("placement {0} is named more than once")]
    PlacementNamedTwice(PlacementRef),
    /// その ID のクリップは、曲にない。何も変えていない。
    #[error("{0} is not in the song")]
    NotInTheSong(PlacementRef),
    /// ノート・線の点・ワープのマーカーが、文書の全体で多すぎる。何も変えていない。
    #[error(
        "a project holds at most {MAX_PARTS} notes, envelope points and warp markers, and this would make {found}"
    )]
    TooManyParts { found: usize },
    #[error("note {0} does not exist")]
    NoSuchNote(NoteRef),
    /// まとめて直すノートを、1 つも書いていない。何も変えていない。
    #[error("no notes were named: name at least one")]
    NoNotesNamed,
    /// `all` と書いたが、クリップにノートがない。何も変えていない。
    #[error("the clip at track {track} / scene {scene} has no notes, so there is nothing to edit")]
    NothingToEdit { track: TrackRef, scene: ClipRef },
    /// 同じノートを 2 度書いた (番号と ID で 1 度ずつでも)。何も変えていない。
    #[error("note {0} is named more than once")]
    NoteNamedTwice(NoteRef),
    #[error("slot track {track} / scene {scene} is empty")]
    EmptySlot { track: TrackRef, scene: ClipRef },
    #[error("{} has no device {device}", .track.named())]
    NoSuchDevice { track: HostRef, device: DeviceRef },
    #[error("track {track} has no pad {pad}")]
    NoSuchPad { track: TrackRef, pad: PadRef },
    /// ドラムのパッドの決まりに反する。何も変えていない。
    #[error("{0}")]
    Pad(#[from] PadError),
    #[error("asset {0} does not exist")]
    NoSuchAsset(AssetRef),
    #[error("MIDI mapping {0} does not exist")]
    NoSuchMapping(MappingRef),
    /// アセットが使われているので、消せない。何も変えていない。
    #[error("asset {asset} is used by {by}: remove that use first")]
    AssetInUse { asset: AssetId, by: Location },
    /// 足す音の中身のファイルを、いま片付けている ([`crate::Session::bar`])。終われば、足せる。何も変えていない。
    #[error("the audio file of {name} is being put away right now, because nothing used it: try again in a moment")]
    SoundLeaving { name: String },
    /// パラメータの値が通らない (範囲の外、数でない、そのデバイスにないパラメータ)。何も変えていない。
    #[error("invalid parameter: {0}")]
    InvalidParam(#[from] ParamError),
    /// ストリップかマスターの値が通らない (範囲の外、数でない)。何も変えていない。
    #[error("invalid parameter: {0}")]
    InvalidMix(#[from] MixError),
    /// 音の行き先の決まりに反する (輪、深すぎる入れ子、グループやリターンでない宛先)。何も変えていない。
    #[error("{0}")]
    Routing(#[from] RoutingError),
    /// クリップを持つトラックにしかできない操作を、リターンかグループにした。何も変えていない。
    #[error("track {track} is a {role}: it has no clips, no instrument and nothing to record")]
    NoClips { track: TrackRef, role: TrackRole },
    /// 音源のあるトラックにしかできない操作を、オーディオトラックにした。何も変えていない。
    #[error("track {track} is an audio track: it has no instrument")]
    NoInstrument { track: TrackRef },
    /// ノートのクリップを、オーディオトラックに置こうとした。何も変えていない。
    #[error("track {track} is an audio track: a clip of notes goes on a track with an instrument (track-add)")]
    NeedsInstrumentTrack { track: TrackRef },
    /// オーディオのクリップを、音源のあるトラックに置こうとした。何も変えていない。
    #[error("track {track} plays notes: an audio clip goes on an audio track (audio-track-add)")]
    NeedsAudioTrack { track: TrackRef },
    /// 入力の音を聞くのは、オーディオトラックだけ。何も変えていない。
    #[error(
        "track {track} plays notes: only an audio track can monitor an input (audio-track-add)"
    )]
    NothingToMonitor { track: TrackRef },
    /// 空いているスロットにしか置けないものを、クリップのあるスロットに置こうとした。何も変えていない。
    #[error("slot track {track} / scene {scene} already has a clip: clear it first (clip-clear)")]
    SlotTaken { track: TrackRef, scene: SceneRef },
    /// トラックを、並びの外に置こうとした。何も変えていない。
    #[error("a track cannot go to position {position}: the last place here is {last} (a group moves with everything in it)")]
    NoSuchTrackPlace { position: usize, last: usize },
    /// シーンを、並びの外に置こうとした。何も変えていない。
    #[error("a scene cannot go to position {position}: the last place here is {last}")]
    NoSuchScenePlace { position: usize, last: usize },
    /// クリップを下へ複製しようとしたが、その下に空いているスロットがない。何も変えていない。
    #[error("track {track} has no empty slot below scene {scene}: add a scene first (scene-add)")]
    NoEmptySlotBelow { track: TrackRef, scene: ClipRef },
    /// ノートを、オーディオのクリップで編集しようとした。何も変えていない。
    #[error("the clip at track {track} / scene {scene} plays a sound: it has no notes")]
    NotANoteClip { track: TrackRef, scene: ClipRef },
    /// 音の鳴らし方を、ノートのクリップで設定しようとした。何も変えていない。
    #[error("the clip at track {track} / scene {scene} plays notes: it has no sound to change")]
    NotAnAudioClip { track: TrackRef, scene: ClipRef },
    /// オーディオクリップの値が通らない (範囲の外、数でない)。何も変えていない。
    #[error("invalid parameter: {0}")]
    InvalidClipParam(#[from] ClipParamError),
    /// ワープが通らない (マーカーの順、数、テンポの範囲)。何も変えていない。
    #[error("{0}")]
    Warp(#[from] WarpError),
    /// エンベロープが通らない (動かせない値、点の順、数)。何も変えていない。
    #[error("{0}")]
    Envelope(#[from] EnvelopeError),
    /// LFO が通らない (範囲の外の値、動かせない先、数)。何も変えていない。
    #[error("{0}")]
    Lfo(#[from] LfoError),
    #[error("{} has no LFO {lfo}", .track.named())]
    NoSuchLfo { track: HostRef, lfo: LfoRef },
    /// チェーンの決まりに反する (音源は動かせない、多すぎる、置けない位置)。何も変えていない。
    #[error("{0}")]
    Chain(#[from] ChainError),
    #[error("{track} has no rack {rack}", track = track.named())]
    NoSuchRack { track: HostRef, rack: RackRef },
    #[error("rack {rack} of {track} has no chain {chain}", track = track.named())]
    NoSuchRackChain {
        track: HostRef,
        rack: RackRef,
        chain: RackChainRef,
    },
    #[error("{track} has no macro {macro}", track = track.named())]
    NoSuchMacro { track: HostRef, r#macro: MacroRef },
    /// ラックを壊すことになる (中へ挿す、中から出す)。何も変えていない。
    #[error("{0}")]
    Rack(#[from] RackError),
    #[error("invalid value: {0}")]
    InvalidValue(#[from] ValueError),
    /// コマンドが前提にした revision が、いまの revision と違う。何も変えていない。
    #[error(
        "the project is at revision {actual}, but the command expected revision {expected}: \
         read the project again and retry"
    )]
    StaleRevision {
        expected: Revision,
        actual: Revision,
    },
    #[error("this project has run out of {0}")]
    Exhausted(Supply),
    /// バッチの中のコマンドが通らなかった。`position` は 1 始まりで、何番めのコマンドか。何も変えていない。
    #[error("command {position} of the batch: {source} (nothing was changed)")]
    InBatch {
        position: usize,
        source: Box<CommandError>,
    },
    /// バッチにまとめられるのは編集だけ。
    #[error("only edits can go into a batch, not undo, redo or playback commands")]
    NotAnEdit,
    #[error("a batch needs at least one command")]
    EmptyBatch,
    /// ジェスチャーの合言葉を、編集ではないコマンドに付けた。
    #[error("a gesture key goes with an edit, not with undo, redo or playback commands")]
    GestureNeedsEdit,
    /// 履歴の中の変更が、いまのプロジェクトに合わない。コマンドが作った履歴では起きない。何も変えていない。
    #[error("the history does not fit the project: {0}")]
    BrokenHistory(String),
    /// 音声エンジンがまだ受け取っていない起動・停止が、トラックに溜まりすぎている。何も変えていない。
    #[error(
        "track {track} already has {limit} launches or stops that the audio engine has not taken yet: \
         wait a moment and retry, or use track-stop-now"
    )]
    TooManyLaunches { track: TrackId, limit: usize },
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
}
