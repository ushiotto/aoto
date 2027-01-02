//! 取り込む前の音を読んで鳴らす仕事 (試し聞き。[`aoto_ipc::Request::SoundPlay`])。
//!
//! ここにあるのは、読むところだけ。どの音を鳴らすか・いつ止めるかは、音を鳴らす側 ([`crate::Sound::play`]) が決める: 出力の流れと同じ
//! ところで決めないと、止めたあとに鳴り始めうる。仕事 ([`crate::jobs`]) にもしない: 終わりを待つ依頼がなく、文書とも関わらない。
//!
//! [`Play`] を [`Play::run`] するのは、専用のスレッド 1 つ。OS の呼び出しの中で止まりうるので、[`Pulse`] で見る。

use std::ops::Range;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use aoto_core::{Beats, Bpm, LaunchQuantize};
use aoto_file::sounds::{hear, Listener};
use aoto_file::{Heard, Progress};
use aoto_ipc::{Refusal, SoundSeen};

use crate::answering::Answering;
use crate::jobs::{AssetsOf, Disk};
use crate::{refusal, Error};

/// 音を合わせる曲の、鳴り始めるはずのところ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beside {
    /// そこでの曲のテンポ。
    pub tempo: Bpm,
    /// 曲が動いているなら、起動が待つ境界。待たないなら `None`。
    pub beat: Option<LaunchQuantize>,
    /// 鳴り始めるはずの拍。読み終わるまでに過ぎれば、もっと先になる。
    pub place: Beats,
    /// そこでの 1 小節の長さ。拍より前の音 (弱起) は、これより長くは鳴らさない。
    pub bar: Beats,
}

/// 鳴らすと頼まれた音 1 つの、読む部分。
#[must_use = "run するまで、何も読まれない"]
pub struct Play {
    files: Disk,
    /// 進み具合を数えない、もとのディスク。もう 1 度作るとき ([`Play::again`]) のもの。
    disk: Disk,
    progress: Arc<Progress>,
    path: PathBuf,
    /// プロジェクトの音なら、どのフォルダの、どのファイルか。探すのは、読むスレッド: 答えないドライブで、アプリを止めない。
    stored: Option<(AssetsOf, String)>,
    seen: Option<SoundSeen>,
    only: Option<Range<u64>>,
    /// 合わせる曲。曲に合わせて鳴らせないもの (クリップの音の一部) なら `None`。
    song: Option<Beside>,
}

/// 切る前のスライスを聞けない理由。何も鳴らしていない。
#[derive(Debug, thiserror::Error)]
pub enum HearError {
    #[error("the clip plays notes: only an audio clip has a sound to hear a part of")]
    Notes,
    #[error("there is nothing to hear from frame {start} to {end}: the sound has {frames} frames")]
    Nothing { start: u64, end: u64, frames: u64 },
}

impl Play {
    pub(crate) fn new(files: &Disk, path: &Path, seen: Option<&SoundSeen>) -> Self {
        let progress = Arc::new(Progress::default());
        Self {
            files: Arc::new(Heard {
                files: Arc::clone(files),
                progress: Arc::clone(&progress),
            }),
            disk: Arc::clone(files),
            progress,
            path: path.to_owned(),
            stored: None,
            seen: seen.cloned(),
            only: None,
            song: None,
        }
    }

    /// 文書のフォルダ `place` の音 `file` の、`frames` のところだけ。
    pub(crate) fn stored(files: &Disk, place: AssetsOf, file: String, frames: Range<u64>) -> Self {
        let shown = place.shown().join(&file);
        Self {
            stored: Some((place, file)),
            only: Some(frames),
            ..Self::new(files, &shown, None)
        }
    }

    /// 曲の `song` に合わせて鳴らせるもの ([`Play::run_in_time`])。曲が動いていれば、起動と同じ境界を待てる。
    /// 合わせるかは、設定しだい。
    pub(crate) fn beside(mut self, song: Beside) -> Self {
        let beat = song.beat.filter(|own| *own != LaunchQuantize::None);
        self.song = Some(Beside { beat, ..song });
        self
    }

    /// 同じ音を、曲のほかのところ `song` に合わせて、はじめから読み直すもの。
    pub fn again(&self, song: Beside) -> Self {
        Self::new(&self.disk, &self.path, self.seen.as_ref()).beside(song)
    }

    /// 曲に合わせるなら、曲のどこに。
    #[must_use]
    pub const fn song(&self) -> Option<Beside> {
        self.song
    }

    /// 人に見せるパス。プロジェクトの音では、プロジェクトファイルのリンクをたどっていない。
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 外から見て、やめさせるための口。
    #[must_use]
    pub fn pulse(&self) -> Pulse {
        Pulse(Arc::clone(&self.progress))
    }

    /// 頭から読んで `listener` に渡す。返すのは、終わりまで渡したか。答えないディスクでは、戻らないこともある。
    /// 中で panic しても、失敗として返る。
    ///
    /// # Errors
    ///
    /// 読めないとき、途中で変わったとき、やめさせられたとき。
    pub fn run(self, listener: &mut dyn Listener) -> Result<bool, Refusal> {
        let seen = self.seen.map(|seen| seen.0.as_str().into());
        let read = || {
            let path = match &self.stored {
                Some((place, file)) => place.find(&*self.files)?.path().join(file),
                None => self.path.clone(),
            };
            hear(
                &*self.files,
                &self.progress,
                &path,
                seen.as_ref(),
                self.only.clone(),
                listener,
            )
        };
        let heard = catch_unwind(AssertUnwindSafe(read));
        let heard = heard.map_or(Err(Error::JobBroke), |heard| heard.map_err(Error::File));
        heard.map_err(|error| refusal(&error))
    }
}

/// 読んでいる [`Play`] を、ほかのスレッドから見るもの。
#[derive(Debug, Clone)]
pub struct Pulse(Arc<Progress>);

impl Pulse {
    /// やめさせる。読むのは、次のひとかたまりの前で止まる。
    pub fn cancel(&self) {
        self.0.cancel();
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }

    /// 音がたまっているので、読まずに待っている。待つあいだ、5 秒より短い間をおいて呼び続ける: 休んでいるのを、ディスクが答えないのと
    /// 取り違えない。
    pub fn rest(&self) {
        self.0.rest();
    }

    /// 読み終えた音を作り直している。読まずに計算しているのを、ディスクが答えないのと取り違えない。
    pub(crate) fn work(&self) {
        self.0.answer();
    }

    /// 休んだ回数 ([`Pulse::rest`])。増えていれば、音をもう入れられないところまで、ためてある。
    #[must_use]
    pub fn rests(&self) -> u64 {
        self.0.rests()
    }

    /// 終わった読み書きと、休んだ回数。増えていれば、読んでいるスレッドは進んでいる。
    #[must_use]
    pub fn answers(&self) -> u64 {
        self.0.answers()
    }
}

/// 読んでいるスレッドが、答えないディスクを待っていないかの見張り ([`crate::STUCK_AFTER`])。
#[derive(Debug)]
pub struct Vigil {
    pulse: Pulse,
    answering: Answering,
}

impl Vigil {
    #[must_use]
    pub fn over(pulse: Pulse) -> Self {
        Self {
            pulse,
            answering: Answering::default(),
        }
    }

    /// 時刻 `now` に見る。返すのは、答えないとみなしたか。1 度そうみなしたら、変わらない。
    pub fn look(&mut self, now: Duration) -> bool {
        self.answering.look(now, self.pulse.0.answers());
        self.is_stuck()
    }

    #[must_use]
    pub const fn is_stuck(&self) -> bool {
        self.answering.has_given_up()
    }
}
