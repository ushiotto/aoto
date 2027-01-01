//! エンジンの時計と、ループするクリップのノートをフレームに置く計算。
//!
//! # 契約
//!
//! - **時計は整数のフレーム。** 拍は、フレームから [`Timeline::beats_at`] で求める (`aoto_core` の `time` の正確な変換)。
//!   浮動小数の拍を足し込まないので、何時間たってもノートは同じフレームに来る。
//! - **テンポの変更は、時計を付け替える。** [`Timeline::retempo`] は、変更のフレームと、そこでの拍を新しい起点にする。
//!   起点の拍は tick に満たない端数まで持ち越すので、位置は途切れず、変更をまたいでもイベントは増えも減りもせず、
//!   何度変えても遅れない (終わりの位置は、区間ごとの進みを有理数のまま足して切り捨てた値ちょうど)。
//!   いまと同じテンポへの変更は、何も変えない。
//! - **曲の途中のテンポの変化** ([`Timeline::cross`])。変化は、たいていフレームの途中にある。そのフレームは 1 つだけで書き、
//!   そこだけは、頭から変化までを前のテンポで、残りを新しいテンポで進む時計を使う (1 フレームに変化がいくつあっても 1 つ)。
//!   次のフレームで、時計を新しいテンポに付け替える。どちらも区間は 1 つなので、拍を求める手間は変わらない。
//!   ループの折り返し ([`Timeline::turn`]) も同じ: 折り返したフレームの残りは、折り返した先のテンポで進む。
//!   残った時間をテンポの間で移すときだけ、丸める。向きはいつも進むほうで、大きさは、変化か折り返しを 1 つ越えるたびに
//!   `1 / (60,000,000 × サンプルレート)` tick を、そこのテンポで進む時間まで (1 フレームの `1 / (9,676,800 × 1,000,000 × BPM)`): 時計は本当の位置より手前には決して来ない。1,000 個の変化の上を 10,000 周しても
//!   フレームの 1,000 万分の 1 に届かず、フレームも tick も、丸めない計算と同じになる
//!   (違いうるのは、本当の位置が、次の tick のすぐ手前の、その幅の中にあるときだけ)。変化のない曲は、この計算を通らない。
//! - **フレームと拍の丸め。** 拍 `b` のイベントは、その拍を含むフレーム ([`Timeline::frame_at`]) で起きる。
//!   フレーム範囲 `[s, e)` が受け持つ拍は `[beats_at(s), beats_at(e))` で、隣の範囲とすき間も重なりもなくつながる。
//!   だから、ブロックをどう切っても、同じイベントが同じフレームで起きる。
//!   フレームの頭の拍は tick に切り捨てるので、「拍 `b` を含むフレーム」は `beats_at(f) <= b` を満たす最後の `f`。
//!   48 kHz・120 BPM (1 フレーム = 403.2 tick) なら、フレーム 1 の頭は tick 403 で、tick 403 のイベントは
//!   (実時間ではフレーム 0 の終わり 0.2 tick 手前だが) フレーム 1 で起きる。
//! - **拍から tick への丸め。** クリップの長さ、ノートの位置と長さ (どれも浮動小数の拍) は、いちばん近い tick にする。
//!   ノートは 1 tick 以上鳴り (長さが 0 に丸まっても、発音と消音が 1 つずつ、この順に出る)、ループの終わりを越えない。
//!   位置がループの外に丸まったノートと、値が数でないノートは鳴らない。
//! - **ループ。** ループ `j` 回めは拍 `[origin + j * 長さ, origin + (j + 1) * 長さ)` を受け持つ。ループの終わりちょうどの発音は
//!   次の回の頭であり、両方の回で鳴ることも、どちらでも鳴らないこともない。ループの終わりまで鳴るノートの消音は、
//!   次の回の頭と同じ拍に来る。[`MIN_LOOP`] より短いクリップは [`MIN_LOOP`] の長さで回す。
//! - **イベントの順序 (全順序)。** 拍の小さい順。同じ拍なら消音が先、発音が後。それも同じならノートの並び順
//!   (`Clip::notes` の添字)。フレームは拍について単調なので、これはフレームの小さい順でもある。
//!   同じ拍で「消音が先」なので、前のノートやループの前の回の終わりは、同じ高さの次の発音より先に片づく。
//!   複数のクリップを扱うときは、トラックの並び順に 1 つずつ処理する。同じフレームで切り替わるなら、止まるクリップが先。
//! - **起動・停止・切り替え。** [`Playback`] が「どの拍からどの拍まで鳴らすか」を持つ (ブロックの途中でもよい)。
//!   発音がその範囲に入るノートだけが鳴り (どのノートも、発音 1 つと消音 1 つ)、止めた拍でまだ鳴っているものは、
//!   その拍を含むフレームで消音する。起動より前に発音していたはずのノートは鳴らない。
//! - **あふれたとき。** [`EventBuffer`] の大きさは決まっている。入りきらないときは何も捨てず、範囲の前のほうだけを
//!   埋めて、どこまで埋めたかを返す ([`EventBuffer::fill`])。続きは、そこからもう一度呼ぶ。
//!   クリップのノートは、先頭から `MAX_NOTES_PER_CLIP` 個までを鳴らす (コマンドでは、それより多くは作れない)。
//!
//! - **音になるイベントだけの走査。** [`EventBuffer::fill_sounding`] と [`EventBuffer::fill_audible`] は、
//!   [`EventBuffer::fill`] のイベントから、同じフレームで発音して消音するノート (1 フレームも鳴らない) の
//!   発音と消音の組を除いたものを、同じ順序で返す。エンジンはこちらを使う: 鳴らないノートを並べ替えない。
//!
//! # 仕事の量
//!
//! 走査 1 回の仕事は「範囲に入るループの回数 × ノートの数」の足し算と比較で、割り算をするのは
//! 範囲の外で消音するノート (`until`) と、範囲の先頭で鳴っているノートだけ。フレームと拍の対応は、範囲の先頭から
//! [`TABLE_FRAMES`] フレームぶんを足し算で表にして引く (イベントがまばらなら表を作らず、その数回だけ割り算をする)。ノートの位置 (浮動小数の拍) を tick にするのは、
//! 走査 1 回につきノートごとに 1 度。
//!
//! 確保するのは [`EventBuffer::new`] だけ。ほかは確保・ロック・I/O をしない。

use aoto_core::{
    BeatPosition, Beats, Bpm, Clip, FrameRange, Note, SampleFrame, SampleRate, Tempo, TempoClock,
    MAX_BPM, MAX_NOTES_PER_CLIP, MIN_SAMPLE_RATE_HZ, TICKS_PER_BEAT,
};

/// フレームと拍の対応を表にして引く範囲 (走査する範囲の先頭から)。エンジンが 1 度に処理するフレーム数と同じ。
/// これより長い範囲を頼んでもよい (表の先は、1 つずつ割り算で求める)。
pub(crate) const TABLE_FRAMES: usize = 1024;

/// ループの長さの下限 (1/480 拍)。これより短いクリップは、この長さで回す。
///
/// どのテンポ・サンプルレートでも 1 フレームぶんの拍より長いので、1 フレームの中でループが 2 回以上始まることがない。
/// 1 フレームに来るイベントの数に上限ができ、[`EventBuffer`] がいつも 1 フレーム以上進める。
pub const MIN_LOOP: Beats = aoto_core::MIN_CLIP_LOOP;

const _: () = assert!(
    MIN_LOOP.ticks() as f64 * 60.0 * MIN_SAMPLE_RATE_HZ as f64 >= TICKS_PER_BEAT as f64 * MAX_BPM,
    "MIN_LOOP が 1 フレームぶんの拍より短くなり、1 フレームにループが何回も入ります。\
     MIN_LOOP を、最高のテンポ・最低のサンプルレートでの 1 フレームぶんの tick 数以上にしてください"
);

/// [`EventBuffer`] に入るイベントの数。ループ 2 回ぶん (1 回につき、ノートごとに発音と消音) が必ず入る大きさ。
pub(crate) const EVENT_CAPACITY: usize = MAX_NOTES_PER_CLIP * 4;

/// エンジンの時計。フレーム (再生を始めてからの整数の位置) と拍を、正確に行き来する。
///
/// 持つのは、いまのテンポ 1 つだけ。変化の並び ([`Tempo`]) は計画のもので、越えるところで借りる ([`cross`](Self::cross))。
/// 付け替えた点より前のテンポは持たない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    /// いまのテンポの時計。頭は、最後にテンポを変えたフレーム (変えていなければフレーム 0)。
    clock: TempoClock,
    /// `clock` が、テンポの変わるフレームの 1 フレームだけのものなら、そのフレームの頭までの時計。
    plain: Option<TempoClock>,
    bpm: Bpm,
    /// [`whole_ticks_per_frame`](Self::whole_ticks_per_frame) の値。
    frame_ticks: u64,
}

/// このテンポとサンプルレートで、1 フレームに必ず入る tick 数 (端数は切り捨て)。
pub(crate) fn whole_ticks_per_frame(sample_rate: SampleRate, bpm: Bpm) -> u64 {
    TempoClock::constant(bpm, sample_rate)
        .beats_at(SampleFrame::new(1))
        .ticks()
}

impl Timeline {
    /// フレーム 0 が拍 0 の時計。
    #[must_use]
    pub fn new(sample_rate: SampleRate, bpm: Bpm) -> Self {
        Self {
            clock: TempoClock::constant(bpm, sample_rate),
            plain: None,
            bpm,
            frame_ticks: whole_ticks_per_frame(sample_rate, bpm),
        }
    }

    /// フレーム `at` の頭が `position` の時計 (`at` を起点にする。[`retempo`](Self::retempo) の直後と同じ形)。
    /// 別のサンプルレートの時計が止まった位置 ([`position_at`](Self::position_at)) から、続けるときに使う。
    #[must_use]
    pub fn anchored(
        sample_rate: SampleRate,
        bpm: Bpm,
        at: SampleFrame,
        position: BeatPosition,
    ) -> Self {
        Self {
            clock: TempoClock::anchored(bpm, sample_rate, at, position),
            plain: None,
            bpm,
            frame_ticks: whole_ticks_per_frame(sample_rate, bpm),
        }
    }

    /// フレームの頭での位置を、tick に満たない端数まで。起点より前のフレームは、起点の位置になる。
    #[must_use]
    pub fn position_at(&self, frame: SampleFrame) -> BeatPosition {
        self.clock.position_at(frame)
    }

    /// 1 フレームに必ず入る tick 数 (端数は切り捨て)。どのフレームが受け持つ tick も、この数か、それより 1 多い
    /// (テンポを付け替えたあとも。折り返したフレーム ([`wrap`](Self::wrap)) だけは、足りないぶんを差し引くので少ない)。
    /// だから、これより長いノートは必ずフレームの境をまたぎ、
    /// これ以下の長さのノートがまたぐ境は 1 つまで。[`crate::plan`] の索引が、ノートをこの長さで分ける。
    #[must_use]
    pub const fn whole_ticks_per_frame(&self) -> u64 {
        self.frame_ticks
    }

    /// `frame`、`frame + 1`、… の頭での拍 ([`beats_at`](Self::beats_at) と同じ値を、足し算で)。
    pub(crate) fn beats_from(&self, frame: SampleFrame) -> impl Iterator<Item = Beats> + '_ {
        self.clock.beats_from(frame)
    }

    /// 時計の起点のフレーム: 最後に [`retempo`](Self::retempo) したフレーム (していなければ 0)。
    /// これより前のフレームは、どれも起点の拍になる (拍が進まない) ので、そこではイベントは起きない:
    /// 起点より前から始まる範囲のイベントは、すべて起点のフレーム以降に来る。
    #[must_use]
    pub const fn origin(&self) -> SampleFrame {
        self.clock.origin()
    }

    #[must_use]
    pub const fn bpm(&self) -> Bpm {
        self.bpm
    }

    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.clock.sample_rate()
    }

    /// `at` から先のテンポを `bpm` にする。`at` での位置は、tick に満たない端数まで変わらない (そこを新しい起点にする)。
    ///
    /// `at` は、前の変更と同じか、それより後のフレーム (前なら、前の変更のフレームで起きたことにする)。
    pub fn retempo(&mut self, at: SampleFrame, bpm: Bpm) {
        self.plain = None;
        self.clock.retempo(at, bpm);
        self.bpm = bpm;
        self.frame_ticks = whole_ticks_per_frame(self.clock.sample_rate(), bpm);
    }

    /// 拍 `from` を含むフレーム `at` で、拍 `to` へ折り返す。`at` の頭が `to` になり、1 周はちょうど `from - to`
    /// (端数を次のフレームで差し引くので、何周しても早くならない。[`TempoClock::wrap`])。確保しない。
    pub fn wrap(&mut self, at: SampleFrame, from: Beats, to: Beats) {
        self.clock.wrap(at, from, to);
    }

    /// 曲のテンポ `tempo` に従って、フレーム `frame` を書けるようにする: 頭までに変化を越えていれば、そのテンポに付け替え、途中に変化が
    /// あれば、このフレームだけの時計にする。そのフレームは、1 つだけで書く ([`until_change`](Self::until_change))。
    /// 同じフレームでもう 1 度呼んでも、何も変わらない。付け替えたら、そこで終わった時計を返す。確保しない。
    pub(crate) fn cross(&mut self, tempo: &Tempo, frame: SampleFrame) -> Option<TempoClock> {
        let done = self.plain.is_some() && self.clock.origin() >= frame;
        if done || (self.plain.is_none() && tempo.is_constant()) {
            return None;
        }
        let now = self.clock.beats_at(frame);
        let bpm = tempo.at(now);
        let ended = (self.plain.is_some() || self.bpm != bpm).then(|| self.plain().clone());
        if ended.is_some() {
            self.retempo(frame, bpm);
        }
        self.blend(tempo, now, frame);
        ended
    }

    /// 計画が替わって、曲のテンポが `tempo` になった。フレーム `frame` はまだ書いていないので、そこで前の計画の変化を越えるつもりだったなら、
    /// なかったことにして、頭から決め直す。
    pub(crate) fn adopt(&mut self, tempo: &Tempo, frame: SampleFrame) {
        let bpm = tempo.at(self.clock.beats_at(frame));
        if self.plain.is_some() || self.bpm != bpm {
            self.retempo(frame, bpm);
        }
        self.cross(tempo, frame);
    }

    /// 付け替えたばかりか、同じテンポで進んできた時計で、フレーム `frame` の途中の変化を越えるようにする。
    fn blend(&mut self, tempo: &Tempo, now: Beats, frame: SampleFrame) {
        if let Some(blended) = self.clock.blended(frame, tempo.after(now)) {
            self.bend(blended);
        }
    }

    fn bend(&mut self, blended: TempoClock) {
        let start = blended.origin();
        let next = blended.beats_at(start.saturating_add(1)).ticks();
        self.frame_ticks = next - blended.beats_at(start).ticks();
        self.plain = Some(std::mem::replace(&mut self.clock, blended));
    }

    /// 拍 `from` を含むフレーム `at` で、拍 `to` へ折り返す。`at` の頭が `to` になり、1 周はちょうど `from - to`
    /// (端数を次のフレームで差し引くので、何周しても早くならない。[`TempoClock::turned`])。確保しない。
    pub(crate) fn turn(&mut self, at: SampleFrame, from: Beats, to: Beats, tempo: &Tempo) {
        if tempo.is_constant() {
            self.wrap(at, from, to);
            return;
        }
        let clock = self.plain();
        let before = tempo.after(clock.beats_at(at));
        let turned = clock.turned(
            at,
            (from, before, tempo.at(from)),
            (to, tempo.after(to), tempo.at(to)),
        );
        self.bpm = tempo.at(to);
        self.clock = turned.plain;
        self.frame_ticks = whole_ticks_per_frame(self.clock.sample_rate(), self.bpm);
        self.plain = None;
        if let Some(blended) = turned.blended {
            self.bend(blended);
        }
    }

    /// `frame` ([`cross`](Self::cross) を済ませてある) から、いまの時計のままで書けるフレーム数。もう変化がなければ `None`。
    pub(crate) fn until_change(&self, tempo: &Tempo, frame: SampleFrame) -> Option<u64> {
        if self.plain.is_some() {
            return Some(1);
        }
        let next = tempo.after(self.beats_at(frame)).first()?;
        // 変化の手前の tick を含むフレームが、変化を越えるフレーム。
        let last = Beats::from_ticks(next.at.ticks().saturating_sub(1));
        let frames = self.frame_at(last).frames_since(frame).unwrap_or(0);
        Some(frames.max(1))
    }

    /// テンポ `tempo` の曲を、頭から止めずに進めて、拍 `beat` を含むフレームを書けるところまで来た時計。手間は、そこまでの変化の数ぶん。
    pub(crate) fn along(sample_rate: SampleRate, tempo: &Tempo, beat: Beats) -> Self {
        let mut timeline = Self::new(sample_rate, tempo.at(Beats::ZERO));
        let mut now = SampleFrame::ZERO;
        timeline.cross(tempo, now);
        while let Some(run) = timeline.until_change(tempo, now) {
            now = now.saturating_add(run);
            if timeline.beats_at(now) > beat {
                break;
            }
            timeline.cross(tempo, now);
        }
        timeline
    }

    /// いまのテンポの時計。テンポの変わるフレームでは、そのフレームの頭までの時計。
    pub(crate) fn plain(&self) -> &TempoClock {
        self.plain.as_ref().unwrap_or(&self.clock)
    }

    /// テンポの変わるフレームを、その 1 フレームだけの時計で書いているか。
    pub(crate) const fn is_blended(&self) -> bool {
        self.plain.is_some()
    }

    /// いま使っている時計。
    pub(crate) const fn clock(&self) -> &TempoClock {
        &self.clock
    }

    /// フレームの頭での拍 (tick 未満は切り捨て)。起点より前のフレームは、起点の拍になる。
    #[must_use]
    pub fn beats_at(&self, frame: SampleFrame) -> Beats {
        self.clock.beats_at(frame)
    }

    /// その拍を含むフレーム。拍 `beats` のイベントはこのフレームで起きる。起点より前の拍は、起点のフレームになる。
    #[must_use]
    pub fn frame_at(&self, beats: Beats) -> SampleFrame {
        self.clock.frame_at(beats)
    }

    /// 拍 `since` のイベントから `now` までに進んだフレーム数。
    ///
    /// `since` が起点より前 (発音のあとでテンポが変わった) なら、いまのテンポがずっと続いていたものとして数える。
    pub(crate) fn frames_since(&self, since: Beats, now: SampleFrame) -> u64 {
        self.plain().frames_since(since, now)
    }

    /// [`frames_since`](Self::frames_since) と同じ。`since` は曲の上の tick で、ループを折り返したあとのクリップでは、
    /// 曲の頭より前 (負) にもなる。
    pub(crate) fn frames_since_tick(&self, since: i64, now: SampleFrame) -> u64 {
        self.plain().frames_since_tick(since, now)
    }

    /// `frame` より前のイベントをすべて済ませた時点で鳴っているノート (ノートの並び順)。
    ///
    /// `frame` ちょうどで消音するノートは含む (その消音は `frame` のイベント)。`frame` ちょうどで発音するノートは含まない。
    /// 範囲の先頭の状態を作るのに使う: ここから [`EventBuffer::fill`] のイベントを順に当てると、
    /// 範囲の終わりの `sounding` と同じ集合になる。
    #[must_use]
    pub fn sounding<'a>(&'a self, playback: &Playback<'a>, frame: SampleFrame) -> Sounding<'a> {
        let position = self.beats_at(frame).ticks();
        Sounding {
            timeline: self,
            notes: playback.notes.iter().enumerate(),
            base: playback.first_base(position),
            playback: *playback,
            position,
            frame,
        }
    }
}

/// クリップ 1 つの鳴らし方: どこを頭にしてループし、どこからどこまで鳴らすか。
///
/// 位置はどれも拍で持つ (テンポが変わっても、音楽の上での位置は動かない)。
/// フレーム `f` で起動・停止するなら、[`Timeline::beats_at`]`(f)` を渡す (そのフレームの最初の拍)。
#[derive(Debug, Clone, Copy)]
pub struct Playback<'a> {
    notes: &'a [Note],
    /// ループの長さ (tick)。
    length: u64,
    /// ループ 0 回めの頭 (tick)。
    origin: u64,
    /// 発音がここ以上、`until` 未満のノートが鳴る (tick)。
    from: u64,
    until: u64,
}

impl<'a> Playback<'a> {
    /// 再生の頭 (拍 0) からループし続けているクリップ。
    #[must_use]
    pub fn looping(clip: &'a Clip) -> Self {
        Self {
            notes: clip
                .notes()
                .get(..MAX_NOTES_PER_CLIP)
                .unwrap_or(clip.notes()),
            length: clip.period().ticks(),
            origin: 0,
            from: 0,
            until: u64::MAX,
        }
    }

    /// ループ 1 回の長さ。
    #[must_use]
    pub const fn length(&self) -> Beats {
        Beats::from_ticks(self.length)
    }

    /// `at` で起動する。クリップの頭が `at` に来る。
    #[must_use]
    pub const fn launched(self, at: Beats) -> Self {
        Self {
            origin: at.ticks(),
            from: at.ticks(),
            ..self
        }
    }

    /// `at` から鳴らす。ループの頭は動かさない (回り続けているクリップに、途中から入る)。
    /// `at` より前に発音していたはずのノートは、次の回まで鳴らない。
    #[must_use]
    pub const fn entered(self, at: Beats) -> Self {
        Self {
            from: at.ticks(),
            ..self
        }
    }

    /// `at` で止める (別のクリップに切り替えるときも)。`at` でまだ鳴っているノートは、`at` で消音する。
    #[must_use]
    pub const fn stopped(self, at: Beats) -> Self {
        Self {
            until: at.ticks(),
            ..self
        }
    }

    /// 鳴らすノート (クリップの先頭から `MAX_NOTES_PER_CLIP` 個まで)。イベントの `note` はこの添字。
    #[must_use]
    pub const fn notes(&self) -> &'a [Note] {
        self.notes
    }

    /// 実際に回すループの長さ ([`MIN_LOOP`] 以上)。
    #[must_use]
    pub const fn loop_length(&self) -> Beats {
        Beats::from_ticks(self.length)
    }

    /// `position` 以降にイベントがありうる最初のループの頭。
    /// (`position` がループの頭ちょうどなら、その前の回: ループの終わりまで鳴るノートの消音が `position` に来る。)
    fn first_base(&self, position: u64) -> u64 {
        let iteration = position
            .saturating_sub(self.origin)
            .div_ceil(self.length)
            .saturating_sub(1);
        // position - origin を超えないので、あふれない。
        self.origin
            .saturating_add(iteration.saturating_mul(self.length))
    }

    /// ループの中での `note` の位置 (ループの頭からの tick。発音と消音)。鳴らないノートは `None`。
    /// [`crate::plan`] が、索引を作るときに使う (丸め方を 1 か所にする)。
    pub(crate) fn ticks_of(&self, note: &Note) -> Option<(u64, u64)> {
        self.span(note).map(|span| (span.start, span.end))
    }

    /// ループの中での `note` の位置。鳴らないノートは `None`。浮動小数の拍を tick にするのは、ここだけ。
    fn span(&self, note: &Note) -> Option<Span> {
        let start = Beats::from_f64(note.start).ok()?.ticks();
        let length = Beats::from_f64(note.length).ok()?.ticks().max(1);
        (start < self.length).then(|| Span {
            start,
            end: start.saturating_add(length).min(self.length),
        })
    }

    /// `base` から始まるループでの `span`。発音が鳴らす範囲の外なら `None`。
    fn place(&self, base: u64, span: Span) -> Option<Instance> {
        let on = base.checked_add(span.start)?;
        if on < self.from || on >= self.until {
            return None;
        }
        Some(Instance {
            on,
            off: base.saturating_add(span.end).min(self.until),
        })
    }

    /// `base` から始まるループでの `note`。鳴らないノートは `None`。
    fn instance(&self, base: u64, note: &Note) -> Option<Instance> {
        self.place(base, self.span(note)?)
    }
}

/// ループの中でのノートの位置 (ループの頭からの tick)。`start < end`、`end` はループの長さ以下。
#[derive(Debug, Clone, Copy)]
struct Span {
    start: u64,
    end: u64,
}

/// ループ 1 回の中のノート 1 つ。`on < off`。
#[derive(Debug, Clone, Copy)]
struct Instance {
    on: u64,
    off: u64,
}

/// 発音か消音か。同じ拍では消音が先。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
    Off,
    /// `until` は、このノートが消音するフレーム。
    On {
        until: SampleFrame,
    },
}

impl EventKind {
    /// 同じ拍の中での順番 (小さいほうが先)。
    pub(crate) const fn rank(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::On { .. } => 1,
        }
    }
}

/// ノートの発音か消音 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Event {
    /// 頼んだ範囲の先頭から何フレームめか。
    pub offset: usize,
    pub frame: SampleFrame,
    /// イベントの拍。順序はこれで決まる。
    pub beats: Beats,
    pub kind: EventKind,
    /// [`Playback::notes`] の添字。
    pub note: usize,
}

/// 範囲の先頭で、すでに鳴っているノート 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SoundingNote {
    /// [`Playback::notes`] の添字。
    pub note: usize,
    /// 発音してから、尋ねたフレームまでに進んだフレーム数。
    pub age: u64,
    /// 消音するフレーム。
    pub until: SampleFrame,
}

/// [`Timeline::sounding`] が返す反復子。
#[derive(Debug, Clone)]
pub struct Sounding<'a> {
    timeline: &'a Timeline,
    notes: std::iter::Enumerate<std::slice::Iter<'a, Note>>,
    playback: Playback<'a>,
    base: u64,
    position: u64,
    frame: SampleFrame,
}

impl Iterator for Sounding<'_> {
    type Item = SoundingNote;

    fn next(&mut self) -> Option<SoundingNote> {
        loop {
            let (index, note) = self.notes.next()?;
            let Some(instance) = self.playback.instance(self.base, note) else {
                continue;
            };
            if instance.on < self.position && self.position <= instance.off {
                return Some(SoundingNote {
                    note: index,
                    age: self
                        .timeline
                        .frames_since(Beats::from_ticks(instance.on), self.frame),
                    until: self.timeline.frame_at(Beats::from_ticks(instance.off)),
                });
            }
        }
    }
}

/// 表を作る手間 (フレームごとに足し算 1 回) に見合うだけ引かれてから、表を作る: 表のフレーム数を
/// この数で割った回数までは、表なしで (割り算で) 答える。イベントのまばらなクリップでは、表を作らずに済む。
const FRAMES_PER_LOOKUP: usize = 16;

/// 走査する範囲の先頭から続くフレームの、頭の tick の表。`starts[i]` が `first + i` フレームの頭。
/// 表の中の tick は、割り算をせずにフレームへ直せる。
#[derive(Debug)]
struct FrameTable {
    first: SampleFrame,
    /// 表にするフレーム数 ([`TABLE_FRAMES`] 以下)。
    frames: usize,
    /// まだ作っていなければ空。
    starts: Vec<u64>,
    /// 表を作る前に引かれた回数。
    lookups: usize,
}

impl FrameTable {
    fn new() -> Self {
        Self {
            first: SampleFrame::ZERO,
            frames: 0,
            starts: Vec::with_capacity(TABLE_FRAMES + 1),
            lookups: 0,
        }
    }

    /// `range` の先頭から [`TABLE_FRAMES`] フレーム (`range` がそれより短ければ `range` の終わり) までを受け持つ。
    /// 表は、何度か引かれてから作る。
    fn reset(&mut self, range: FrameRange) {
        self.first = range.start();
        self.frames =
            usize::try_from(range.len()).map_or(TABLE_FRAMES, |len| len.min(TABLE_FRAMES));
        self.starts.clear();
        self.lookups = 0;
    }

    /// `tick` を含むフレームと、その次のフレームの頭の tick。表の外か、表をまだ作っていなければ `None`
    /// (呼ぶ側は、割り算で求める)。
    fn locate(&mut self, timeline: &Timeline, tick: u64) -> Option<(SampleFrame, u64)> {
        if self.starts.is_empty() {
            self.lookups += 1;
            if self.lookups.saturating_mul(FRAMES_PER_LOOKUP) < self.frames {
                return None;
            }
            self.starts.extend(
                timeline
                    .clock
                    .beats_from(self.first)
                    .take(self.frames + 1)
                    .map(Beats::ticks),
            );
        }
        let (first, last) = (*self.starts.first()?, *self.starts.last()?);
        if tick < first || tick >= last {
            return None;
        }
        // 1 フレームの tick 数はほぼ一定なので、比例で当たりをつけて、前後に直す。
        let frames = u64::try_from(self.frames).ok()?;
        let guess = (tick - first).saturating_mul(frames) / (last - first);
        let mut index = usize::try_from(guess).ok()?;
        while *self.starts.get(index)? > tick {
            index = index.checked_sub(1)?;
        }
        loop {
            let next = *self.starts.get(index + 1)?;
            if tick < next {
                let frame = self.first.saturating_add(u64::try_from(index).ok()?);
                return Some((frame, next));
            }
            index += 1;
        }
    }

    /// `tick` を含むフレーム。表にあれば表から、なければ割り算で求める。
    fn frame_of(&mut self, timeline: &Timeline, tick: u64) -> SampleFrame {
        self.locate(timeline, tick).map_or_else(
            || timeline.frame_at(Beats::from_ticks(tick)),
            |(frame, _)| frame,
        )
    }
}

/// 走査で何を集めるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scan {
    /// 範囲の中のイベントすべて。
    All,
    /// 音になるイベントだけ。
    Audible,
    /// 音になるイベントと、範囲の先頭で鳴っているノート。
    AudibleAndSounding,
}

/// 範囲の中のイベントを、順に並べて持つ置き場。大きさは決まっていて、作るときにだけ確保する。
#[derive(Debug)]
pub struct EventBuffer {
    events: Vec<Event>,
    /// 最後の [`fill_sounding`](Self::fill_sounding) の範囲の先頭で鳴っていたノート。
    sounding: Vec<SoundingNote>,
    /// 走査のあいだだけ使う: 鳴るノートの添字と、ループの中での位置。
    spans: Vec<(usize, Span)>,
    table: FrameTable,
}

impl Default for EventBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBuffer {
    #[must_use]
    pub fn new() -> Self {
        Self {
            events: Vec::with_capacity(EVENT_CAPACITY),
            sounding: Vec::with_capacity(MAX_NOTES_PER_CLIP),
            spans: Vec::with_capacity(MAX_NOTES_PER_CLIP),
            table: FrameTable::new(),
        }
    }

    /// 最後の走査 ([`fill`](Self::fill) など) が埋めたイベント。順序はモジュール先頭の「イベントの順序」。
    #[must_use]
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// 最後の [`fill_sounding`](Self::fill_sounding) の範囲の先頭で鳴っていたノート (ノートの並び順)。
    /// [`Timeline::sounding`] と同じもの。ほかの走査のあとは空。
    #[must_use]
    pub fn sounding(&self) -> &[SoundingNote] {
        &self.sounding
    }

    /// `range` の中で起きる `playback` のイベントを、順に並べて入れる。返すのは、埋めた範囲。
    ///
    /// 返る範囲は `range` と同じところから始まり、`range` が空でなければ 1 フレーム以上ある。
    /// 全部が入りきらなければ `range` より短い。そのときは、返った範囲の終わりから続きを頼む。
    /// 返った範囲の中のイベントは、すべて入っている (捨てない)。
    pub fn fill(
        &mut self,
        timeline: &Timeline,
        playback: &Playback<'_>,
        range: FrameRange,
    ) -> FrameRange {
        self.scan(timeline, playback, range, Scan::All)
    }

    /// [`fill`](Self::fill) と同じだが、音になるイベントだけを入れる: 同じフレームで発音して消音するノート
    /// (1 フレームも鳴らない) の発音と消音は、どちらも入れない。順序は `fill` と同じ。
    ///
    /// 返る範囲は `fill` と違ってよい (入れるイベントが少ないぶん、長く進める)。続きの頼み方は同じ。
    pub fn fill_audible(
        &mut self,
        timeline: &Timeline,
        playback: &Playback<'_>,
        range: FrameRange,
    ) -> FrameRange {
        self.scan(timeline, playback, range, Scan::Audible)
    }

    /// [`fill_audible`](Self::fill_audible) に加えて、`range` の先頭で鳴っているノートを
    /// [`sounding`](Self::sounding) に入れる。ノートを見るのは 1 度だけ。
    ///
    /// 音を作る側は、範囲の最初にこれを呼んで鳴っているノートを作り、イベントを順に当てる。
    /// 入りきらなかった続きは `fill_audible` で頼む (鳴っているノートは、当ててきたイベントが持っている)。
    pub fn fill_sounding(
        &mut self,
        timeline: &Timeline,
        playback: &Playback<'_>,
        range: FrameRange,
    ) -> FrameRange {
        self.scan(timeline, playback, range, Scan::AudibleAndSounding)
    }

    fn scan(
        &mut self,
        timeline: &Timeline,
        playback: &Playback<'_>,
        range: FrameRange,
        scan: Scan,
    ) -> FrameRange {
        self.events.clear();
        self.sounding.clear();
        // ノートの位置を tick にするのは 1 度だけにして、ループの回ごとに使い回す。
        self.spans.clear();
        self.spans.extend(
            playback
                .notes
                .iter()
                .enumerate()
                .filter_map(|(index, note)| Some((index, playback.span(note)?))),
        );
        if self.spans.is_empty() {
            return range;
        }
        self.table.reset(range);
        let start = timeline.beats_at(range.start()).ticks();
        let end = timeline.beats_at(range.end()).ticks();
        let mut covered = range;
        let mut base = playback.first_base(start);
        // 範囲の先頭で鳴っているのは、最初の回のノートだけ (ノートはループの終わりを越えない)。
        let mut at_start = scan == Scan::AudibleAndSounding;
        while base < end || at_start {
            // ループ 1 回ぶんが入らなければ、その回の頭を含むフレームの手前までで切る。
            // 最初の 2 回は必ず入り、2 回めの終わりは range の先頭より 1 フレーム以上先にある (MIN_LOOP)。
            if EVENT_CAPACITY - self.events.len() < self.spans.len() * 2 {
                let stop = timeline.frame_at(Beats::from_ticks(base)).min(range.end());
                covered = FrameRange::new(range.start(), stop).unwrap_or(range);
                break;
            }
            for (index, span) in &self.spans {
                let Some(Instance { on, off }) = playback.place(base, *span) else {
                    continue;
                };
                if at_start && on < start && start <= off {
                    self.sounding.push(SoundingNote {
                        note: *index,
                        age: timeline.frames_since(Beats::from_ticks(on), range.start()),
                        until: self.table.frame_of(timeline, off),
                    });
                }
                let starts_here = (start..end).contains(&on);
                let stops_here = (start..end).contains(&off);
                if !starts_here && !stops_here {
                    continue;
                }
                let off_frame = self.table.frame_of(timeline, off);
                if starts_here {
                    // 表にあれば: 次のフレームの頭より前に消音するなら、同じフレーム。
                    let (on_frame, same_frame) = self.table.locate(timeline, on).map_or_else(
                        || {
                            let frame = timeline.frame_at(Beats::from_ticks(on));
                            (frame, frame == off_frame)
                        },
                        |(frame, next)| (frame, off < next),
                    );
                    // 1 フレームも鳴らないノートは、音になるイベントだけの走査では、発音も消音も入れない。
                    if same_frame && scan != Scan::All {
                        continue;
                    }
                    self.events.push(Event {
                        offset: offset_in(range, on_frame),
                        frame: on_frame,
                        beats: Beats::from_ticks(on),
                        kind: EventKind::On { until: off_frame },
                        note: *index,
                    });
                }
                if stops_here {
                    self.events.push(Event {
                        offset: offset_in(range, off_frame),
                        frame: off_frame,
                        beats: Beats::from_ticks(off),
                        kind: EventKind::Off,
                        note: *index,
                    });
                }
            }
            at_start = false;
            let Some(next) = base.checked_add(playback.length) else {
                break;
            };
            base = next;
        }
        self.events
            .sort_unstable_by_key(|event| (event.beats, event.kind.rank(), event.note));
        let kept = self
            .events
            .partition_point(|event| event.frame < covered.end());
        self.events.truncate(kept);
        covered
    }
}

/// `frame` が `range` の先頭から何フレームめか。
pub(crate) fn offset_in(range: FrameRange, frame: SampleFrame) -> usize {
    usize::try_from(frame.frames_since(range.start()).unwrap_or(0)).unwrap_or(usize::MAX)
}
