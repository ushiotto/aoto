//! 弾いた音 (MIDI の鍵盤と `aoto --live midi-send`)。
//!
//! 文書にも再生の状態にも入らない: 取り消しも保存もなく、計画にもない。[`crate::Engine::render_live`] が、ブロックの中の
//! 起きるフレームと一緒に受け取る ([`LiveEvent`])。
//!
//! - **鳴らすのは、録音の対象 (アーム) にしたトラック。** いくつもあれば、すべてで鳴る。1 つもなければ、鳴らない。
//!   音源の音は、クリップの音と足してから、同じチェーン・ストリップ・センドを通る。曲が止まっていても鳴る。
//! - **発音の置き場は、クリップの発音とは別。** 弾いてもクリップの発音を横取りしないので、アームしただけの曲の音は、1 ビットも変わらない。
//! - **押さえている鍵の表は、エンジンに 1 つ** ([`Keys`])。トラックをまたいで同じ鍵なので、離すと、すべてのトラックで離れる。
//!   あとからアームしたトラックは、次に弾いた鍵から鳴る。アームを外したトラックは、その場で離す。
//! - **鍵は [`KEYS`] 個まで。** 超えたら、いちばん古い鍵を離す (ペダルだけで伸びている鍵が先)。
//! - **ペダルとベンドは、チャンネルごと。** 動かした入力がなくなれば、元に戻る。
//!
//! 離す音が来ないまま鳴り続けないよう、次のときに、必ず離す: 入力がなくなった ([`LiveDeed::Release`])、イベントを落とした・
//! すべて止める ([`LiveDeed::ReleaseAll`])、アームを外した (次の計画までに入れ直しても)、トラックを消した、別の文書にした、
//! 頭に戻した ([`crate::Engine::reset`])。曲の開始と停止は、弾いた音に触らない。音源を替えても、鳴っている音は、
//! 鍵を離すまで前の音源で鳴る。
//!
//! サンプラーのワンショットは、鍵を離しても区間の終わりまで鳴る。上の「必ず離す」ときと、`CC 120` では、ワンショットも止める
//! (設定のリリースの長さで消える)。ペダルや `CC 123` は、指を離したのと同じなので、止めない。
//!
//! 別の文書にすると、鍵は忘れ、ペダルとベンドは残す (足と手は、文書と一緒に離れたりしない)。まだ受け取っていなかったイベントは、
//! 新しい文書で効く。
//!
//! 「すべて止める」コントロールチェンジは 2 通りある: 120 (All Sound Off) は、ペダルを踏んでいてもその場で離し、123 (All Notes Off)
//! と 124〜127 は、指を離したのと同じで、踏んだペダルが上がるまで伸びる。どちらも、消えるときの音の減り方は、鍵を離したときと同じ。
//!
//! 1 フレームも鳴らないうちに離した鍵は、鳴らない ([`crate::voices`] と同じ)。
//!
//! **ドラムのパッドを聞く** ([`LiveDeed::Pad`]。`aoto --live pad-play`) は、鍵ではない: 名指したトラックの、名指したパッドが鳴る。
//! アームしていなくても鳴り、ノートのデバイスは通らず (押したパッドがそのまま聞こえる)、音源の後ろの加工とストリップは通る。
//! 離す人がいないので、[`TAP_SECONDS`] で離す。ペダル・ベンド・チャンネルごとの「止める」は効かず、「すべて止める」では止まる。

use aoto_core::{MidiMessage, PadId, SampleFrame, TrackId};

/// 同時に押さえていられる鍵の数 (ペダルで伸びているものを含む)。発音の数と同じ。
pub const KEYS: usize = crate::voices::VOICES_PER_TRACK;

/// ピッチベンドの幅 (半音)。
pub(crate) const BEND_SEMITONES: f64 = 2.0;

/// ペダルのコントロールチェンジと、踏んだとみなす値。
const SUSTAIN: u8 = 64;
const PEDAL_DOWN: u8 = 64;
/// 音をすべて止める。つまみをすべて戻す。鍵をすべて離す (124〜127 はモードの切り替えで、どれも鍵を離す)。
const ALL_SOUND_OFF: u8 = 120;
const RESET_CONTROLLERS: u8 = 121;
const ALL_NOTES_OFF: u8 = 123;

/// どの入力から来たか。つなぎ直した入力は、別の番号にする。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveSource(pub u32);

/// 弾いた音のイベント 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveEvent {
    /// ブロックの頭からのフレーム数。ブロックより後ろなら、ブロックの最後に効く (次のブロックの頭から聞こえる)。
    pub offset: usize,
    pub deed: LiveDeed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveDeed {
    Message {
        source: LiveSource,
        message: MidiMessage,
    },
    /// この入力がなくなった。押さえていた鍵を離し、踏んでいたペダルとベンドを戻す。
    Release(LiveSource),
    /// すべての鍵を離し、すべてのペダルとベンドを戻す。
    ReleaseAll,
    /// ドラムのパッドを 1 度鳴らす。鳴らないパッド (ミュート、音がない、もうない) なら、何もしない。
    Pad {
        track: TrackId,
        pad: PadId,
        velocity: u8,
    },
}

/// 聞くために鳴らしたパッドを離すまでの長さ。押さえているあいだだけ鳴るパッド (`gated`) も、頭の音が分かる長さ。
pub(crate) const TAP_SECONDS: f64 = 0.25;

/// 離すのを待っている、聞くために鳴らしたパッドの数。超えたら、いちばん古いものを離す。
pub(crate) const TAPS: usize = 16;

/// 聞くために鳴らしたパッドの印 ([`Strike::tag`]) にだけ立つ旗。
const TAP: u64 = 1 << 63;

/// 聞くために鳴らしたパッド 1 つ。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tap {
    pub(crate) track: TrackId,
    /// 弾いた音の置き場での添字 (鍵の表の後ろ) と印。
    pub(crate) index: usize,
    pub(crate) tag: u64,
    /// 弾いたのと同じことになるノートと、強さ。
    pub(crate) struck: (u8, u8),
    /// 離すフレーム。
    until: SampleFrame,
}

/// 離すのを待っているパッド。確保しない。
#[derive(Debug)]
pub(crate) struct Presses {
    table: [Option<Tap>; TAPS],
    struck: u64,
}

impl Presses {
    pub(crate) const NEW: Self = Self {
        table: [None; TAPS],
        struck: 0,
    };

    /// 別の文書になった。
    pub(crate) fn forget(&mut self) {
        self.table = [None; TAPS];
    }

    /// 離すのを待っているもの。
    pub(crate) fn held(&self) -> impl Iterator<Item = &Tap> {
        self.table.iter().flatten()
    }

    /// `track` のパッドを、ノートと強さ `struck` で鳴らし、`until` で離す。返すのは、その印と、場所を空けるために、いま離すもの。
    pub(crate) fn press(
        &mut self,
        track: TrackId,
        struck: (u8, u8),
        until: SampleFrame,
    ) -> (Tap, Option<Tap>) {
        let free = self.table.iter().position(Option::is_none);
        let oldest = || {
            let taps = self.table.iter().enumerate();
            let oldest = taps.min_by_key(|(_, tap)| tap.map(|tap| tap.tag));
            oldest.map_or(0, |(place, _)| place)
        };
        let place = free.unwrap_or_else(oldest);
        self.struck += 1;
        let tap = Tap {
            track,
            index: KEYS + place,
            tag: TAP | self.struck,
            struck,
            until,
        };
        let before = self.table.get_mut(place).and_then(|own| own.replace(tap));
        (tap, before)
    }

    /// `frame` までに離すものを 1 つ取り出す。
    pub(crate) fn due(&mut self, frame: SampleFrame) -> Option<Tap> {
        let mut taps = self.table.iter_mut();
        taps.find_map(|own| own.take_if(|tap| tap.until <= frame))
    }

    /// 次に離すフレーム。
    pub(crate) fn next(&self) -> Option<SampleFrame> {
        self.table.iter().flatten().map(|tap| tap.until).min()
    }
}

/// このメッセージが、弾いた音に効くか。効かないものは、音声スレッドに送らなくてよい。
#[must_use]
pub const fn plays(message: MidiMessage) -> bool {
    match message {
        MidiMessage::NoteOn { .. } | MidiMessage::NoteOff { .. } | MidiMessage::Bend { .. } => true,
        MidiMessage::Control { controller, .. } => {
            controller == SUSTAIN || controller >= ALL_SOUND_OFF
        }
    }
}

/// 押さえている鍵 1 つ。
#[derive(Debug, Clone, Copy)]
struct Key {
    source: LiveSource,
    channel: u8,
    number: u8,
    /// 弾いた順の番号と、入力とチャンネル ([`Strike::tag`])。
    tag: u64,
    /// 指で押さえているか。偽なら、ペダルだけで伸びている。
    down: bool,
}

#[derive(Debug, Clone, Copy)]
struct Channel {
    /// ペダルを踏んでいる入力。
    pedal: Option<LiveSource>,
    /// ベンド (-8192〜8191) と、動かした入力。
    bend: i16,
    bender: LiveSource,
}

impl Channel {
    const RESTING: Self = Self {
        pedal: None,
        bend: 0,
        bender: LiveSource(0),
    };
}

/// 印 ([`Strike::tag`]) の下の 4 bit はチャンネル、その上の 32 bit は入力、残りは弾いた順の番号。
const SOURCE_SHIFT: u32 = 4;
const ORDER_SHIFT: u32 = 36;

/// 弾いた音の集まり。鍵を離したあとも鳴り続ける発音 (鍵の表には、もうない) を、印だけで選ぶ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Group {
    mask: u64,
    value: u64,
}

impl Group {
    pub(crate) const ALL: Self = Self { mask: 0, value: 0 };

    pub(crate) fn channel(channel: u8) -> Self {
        Self {
            mask: TAP | 0x0F,
            value: u64::from(channel & 0x0F),
        }
    }

    fn source(source: LiveSource) -> Self {
        Self {
            mask: TAP | u64::from(u32::MAX) << SOURCE_SHIFT,
            value: u64::from(source.0) << SOURCE_SHIFT,
        }
    }

    /// 印 `tag` の鍵が、何番めに弾いたものか (1 始まり)。
    pub(crate) const fn order(tag: u64) -> u64 {
        tag >> ORDER_SHIFT
    }

    pub(crate) const fn has(self, tag: u64) -> bool {
        tag & self.mask == self.value
    }
}

/// 鍵 1 つの発音。`index` は表の中の場所、`tag` は同じ場所の前の鍵と見分ける印。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Strike {
    pub(crate) index: usize,
    pub(crate) tag: u64,
    pub(crate) pitch: u8,
    pub(crate) velocity: u8,
}

/// 発音のしかたを決めた結果を、トラックの発音に当てる側。
pub(crate) trait Player {
    fn strike(&mut self, strike: Strike, bend: f64);
    /// `index` の場所の、印が `tag` の発音を離す。
    fn release(&mut self, index: usize, tag: u64);
    /// 離したあとも鳴り続けている、`whose` の発音を止める (サンプラーのワンショット)。
    fn stop(&mut self, whose: Group);
    /// チャンネルの、鳴っているすべての発音の高さを、`bend` 倍にする。
    fn bend(&mut self, channel: u8, bend: f64);
}

/// 押さえている鍵と、チャンネルごとのペダルとベンド。確保しない。
#[derive(Debug)]
pub(crate) struct Keys {
    table: [Option<Key>; KEYS],
    channels: [Channel; 16],
    struck: u64,
}

impl Keys {
    pub(crate) const NEW: Self = Self {
        table: [None; KEYS],
        channels: [Channel::RESTING; 16],
        struck: 0,
    };

    /// 押さえている鍵の数 (ペダルで伸びているものを含む)。
    pub(crate) fn count(&self) -> usize {
        self.table.iter().flatten().count()
    }

    /// 別の文書になった。鳴っていた音はもうないので、鍵の表も空ける: 前の文書で押した鍵が、新しい文書で弾く鍵の場所を取らない。
    /// ペダルとベンドは、いまも踏んでいる足と、倒しているホイールなので、そのまま効く。
    pub(crate) fn forget(&mut self) {
        self.table = [None; KEYS];
    }

    pub(crate) fn apply(&mut self, deed: LiveDeed, player: &mut impl Player) {
        match deed {
            LiveDeed::Message { source, message } => self.message(source, message, player),
            LiveDeed::Release(source) => {
                self.lift(player, |key| key.source == source);
                player.stop(Group::source(source));
                for channel in 0..16 {
                    if self
                        .channel(channel)
                        .is_some_and(|own| own.pedal == Some(source))
                    {
                        self.pedal(channel, None, player);
                    }
                    if self
                        .channel(channel)
                        .is_some_and(|own| own.bender == source)
                    {
                        self.bend(source, channel, 0, player);
                    }
                }
            }
            LiveDeed::ReleaseAll => {
                self.lift(player, |_| true);
                player.stop(Group::ALL);
                for channel in 0..16 {
                    self.reset(channel, player);
                }
            }
            // 鍵ではない ([`Presses`])。
            LiveDeed::Pad { .. } => {}
        }
    }

    fn message(&mut self, source: LiveSource, message: MidiMessage, player: &mut impl Player) {
        match message {
            MidiMessage::NoteOn {
                channel,
                key,
                velocity,
            } => self.press(source, channel, key, velocity, player),
            MidiMessage::NoteOff { channel, key } => {
                let pedal = self.channel(channel).is_some_and(|own| own.pedal.is_some());
                let same =
                    |own: &Key| (own.source, own.channel, own.number) == (source, channel, key);
                if pedal {
                    self.sustain(same);
                } else {
                    self.lift(player, same);
                }
            }
            MidiMessage::Bend { channel, value } => self.bend(source, channel, value, player),
            MidiMessage::Control {
                channel,
                controller,
                value,
            } => match controller {
                SUSTAIN => {
                    let down = value >= PEDAL_DOWN;
                    self.pedal(channel, down.then_some(source), player);
                }
                ALL_SOUND_OFF => {
                    self.lift(player, |key| key.channel == channel);
                    player.stop(Group::channel(channel));
                }
                RESET_CONTROLLERS => self.reset(channel, player),
                ALL_NOTES_OFF.. => {
                    self.sustain(|key| key.channel == channel);
                    if self.channel(channel).is_some_and(|own| own.pedal.is_none()) {
                        self.lift(player, |key| key.channel == channel);
                    }
                }
                _ => {}
            },
        }
    }

    fn channel(&self, channel: u8) -> Option<&Channel> {
        self.channels.get(usize::from(channel))
    }

    /// 鍵を押す。同じ鍵がまだ鳴っていれば (ペダルで伸びている)、離してから鳴らす。
    fn press(
        &mut self,
        source: LiveSource,
        channel: u8,
        key: u8,
        velocity: u8,
        player: &mut impl Player,
    ) {
        self.lift(player, |own| {
            (own.source, own.channel, own.number) == (source, channel, key)
        });
        if self.table.iter().all(Option::is_some) {
            // ペダルだけで伸びている鍵 (`down` が偽) が先、その中では古いものが先。
            let oldest = self.table.iter().flatten();
            let oldest = oldest.min_by_key(|own| (own.down, own.tag >> ORDER_SHIFT));
            if let Some(tag) = oldest.map(|own| own.tag) {
                self.lift(player, |own| own.tag == tag);
            }
        }
        let bend = self.channel(channel).map_or(0, |own| own.bend);
        let place = self.table.iter_mut().enumerate();
        let Some((index, place)) = place.into_iter().find(|(_, place)| place.is_none()) else {
            return;
        };
        self.struck += 1;
        let tag = self.struck << ORDER_SHIFT
            | u64::from(source.0) << SOURCE_SHIFT
            | u64::from(channel & 0x0F);
        *place = Some(Key {
            source,
            channel,
            number: key,
            tag,
            down: true,
        });
        player.strike(
            Strike {
                index,
                tag,
                pitch: key,
                velocity,
            },
            ratio(bend),
        );
    }

    /// `whose` の鍵から指が離れた。ペダルで伸びる。
    fn sustain(&mut self, whose: impl Fn(&Key) -> bool) {
        for key in self.table.iter_mut().flatten() {
            if whose(key) {
                key.down = false;
            }
        }
    }

    /// `whose` の鍵を離す。
    fn lift(&mut self, player: &mut impl Player, whose: impl Fn(&Key) -> bool) {
        for (index, place) in self.table.iter_mut().enumerate() {
            if let Some(key) = place.take_if(|key| whose(key)) {
                player.release(index, key.tag);
            }
        }
    }

    fn pedal(&mut self, channel: u8, pedal: Option<LiveSource>, player: &mut impl Player) {
        if let Some(own) = self.channels.get_mut(usize::from(channel)) {
            own.pedal = pedal;
        }
        if pedal.is_none() {
            self.lift(player, |key| key.channel == channel && !key.down);
        }
    }

    fn bend(&mut self, source: LiveSource, channel: u8, value: i16, player: &mut impl Player) {
        if let Some(own) = self.channels.get_mut(usize::from(channel)) {
            own.bender = source;
            if own.bend != value {
                own.bend = value;
                player.bend(channel, ratio(value));
            }
        }
    }

    fn reset(&mut self, channel: u8, player: &mut impl Player) {
        self.pedal(channel, None, player);
        self.bend(LiveSource(0), channel, 0, player);
    }
}

/// ベンドの値を、周波数の倍率にする。真ん中は、ちょうど 1。
fn ratio(value: i16) -> f64 {
    (f64::from(value) / 8192.0 * BEND_SEMITONES / 12.0).exp2()
}
