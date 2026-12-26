//! 録音したテイクの置き場。復旧用のフォルダの中の `takes/`。
//!
//! 録った音は、プロジェクトの音声ファイル (`<文書>.assets`) とは別のところに、届いた順に書く。プロジェクトに入るのは、
//! 終わってから: 取り込み ([`crate::assets::prepare_take`]) と同じ道で、写す。だから、録音の途中で何が起きても、プロジェクトの
//! 参照が、まだ書き終えていない音を指すことはない。
//!
//! # 形
//!
//! ```text
//! takes/<テイクの名前>/audio.pcm   32-bit float (リトルエンディアン)、チャンネル交互。うしろに足すだけで、書き直さない
//! takes/<テイクの名前>/take.log    1 行 1 つの記録。うしろに足すだけ。行の先頭は、番号と中身の SHA-256
//!   {"about":{…}}       どの文書の、どのトラックのスロットのための、どんな形の音か
//!   {"gap":{…}}         欠けたところ (audio.pcm では、同じ長さの無音)
//!   {"durable":{…}}     ここまでの音が、ディスクに届いた (音を届かせてから書く)
//!   {"finished":{…}}    録り終えた
//!   {"published":{…}}   プロジェクトに入った
//!   {"abandoned":{}}    捨てると頼まれた (書いてから消す)
//! ```
//!
//! # 状態
//!
//! 最後の印が、テイクの状態 ([`TakeState`])。書いている途中 ([`Writing`]) のものだけが、続きを書ける: [`Writing::finish`] が使い切る。
//!
//! ```text
//! Writing ──finish──▶ Finished ──(取り込んで参照を足した)──▶ Published
//!    └ 落ちた・書けなくなった: Writing のまま残る。使えるのは、最後の durable まで
//! どの状態からも、頼まれたら Abandoned ──▶ 消える
//! ```
//!
//! - **音の長さを言うのは、記録だけ。** `audio.pcm` が記録より長くても、その先は、届いたと確かめていないので使わない。
//! - **勝手に消さない。** 起動の片付けはここに触らず、取り込んだあとも残す。消すのは [`Takes::discard`] (頼まれたとき) だけ。
//! - 記録の壊れた行は、読み飛ばす。どの行も、それだけで意味が決まり、`durable` は通算なので、1 行が欠けても、後ろの行で足りる。

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;

use aoto_core::{GapReason, TakeGap, TakeSummary, TakeTurn};
use serde::{Deserialize, Serialize};

use crate::dir::{ours_alone, Dir, Found, Look};
use crate::recovery::line;
use crate::{removal, Files};

/// 復旧用のフォルダの中での名前。
const FOLDER: &str = "takes";
pub(crate) const AUDIO: &str = "audio.pcm";
pub(crate) const LOG: &str = "take.log";

/// 記録の形の版。
pub const TAKE_VERSION: u32 = 1;

/// 作るファイルの権限: この利用者だけ。
const PRIVATE_FILE: u32 = 0o600;

/// 記録として読む長さの上限。1 秒に 1 行なら、何日ぶんもある。
const LOG_LIMIT_BYTES: u64 = 64 * 1024 * 1024;

const BYTES_PER_SAMPLE: u64 = 4;

/// テイクが、どこのためのものか。頼まれたときのもの (トラックもスロットも、あとで変わりうる)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct About {
    pub version: u32,
    /// 頼まれた文書 (アプリの中での名前) と、そのファイル (まだ保存していなければ `None`)。
    pub document: String,
    pub path: Option<PathBuf>,
    /// トラックとシーンの ID と、名前。
    pub track: u64,
    pub track_name: String,
    pub scene: u64,
    pub scene_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    /// 頼まれた時刻 (UNIX 時間のミリ秒)。
    pub started_ms: u64,
}

/// 録り終えたときに書くこと。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finished {
    pub frames: u64,
    pub summary: TakeSummary,
    pub turns: Vec<TakeTurn>,
    /// 録れなかった終わりの部分 (`frames` の先)。
    pub missing: Vec<TakeGap>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Line {
    About(About),
    Gap(TakeGap),
    Durable { frames: u64 },
    Finished(Finished),
    Published { document: String, clip: u64 },
    Abandoned {},
}

/// テイクの状態 (最後の印)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeState {
    /// 書いている途中。書いている人がいなければ、途中で止まったもの。
    Writing,
    Finished,
    Published,
    /// 捨てると頼まれたが、消し終えていない。
    Abandoned,
}

/// 置いてあるテイク 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub name: String,
    pub state: TakeState,
    pub about: About,
    /// 使えるフレーム数 (届いたと確かめたもの)。
    pub frames: u64,
    pub gaps: Vec<TakeGap>,
    pub finished: Option<Finished>,
    /// ディスクの上の大きさ (音と記録)。
    pub bytes: u64,
}

/// 読めなかったテイク。中身には触らない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub name: String,
    pub problem: String,
    pub bytes: u64,
}

/// 置いてあるものの一覧。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listing {
    /// 頼まれた時刻の順。
    pub takes: Vec<Stored>,
    pub unreadable: Vec<Unreadable>,
}

impl Listing {
    /// 大きさの合計。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        let takes = self.takes.iter().map(|take| take.bytes);
        let unreadable = self.unreadable.iter().map(|take| take.bytes);
        takes.chain(unreadable).fold(0, u64::saturating_add)
    }
}

/// テイクの音: 開いたファイルと、その形。
#[derive(Debug)]
pub struct Sound {
    pub(crate) file: File,
    pub(crate) channels: u16,
    pub(crate) rate: u32,
    pub(crate) frames: u64,
}

/// 失敗。
#[derive(Debug, thiserror::Error)]
pub enum TakeError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("there is no take named {name} (`aoto --live take-list` lists the ones that exist)")]
    NoSuchTake { name: String },
    #[error("take {name}: its log cannot be read ({problem}). Nothing was changed")]
    Damaged { name: String, problem: String },
}

impl TakeError {
    fn io(path: PathBuf) -> impl FnOnce(std::io::Error) -> Self {
        |source| Self::Io { path, source }
    }
}

/// テイクの置き場。写しは、どれも同じフォルダを指す (書くスレッドと、アプリの層が分け合う)。
#[derive(Debug, Clone)]
pub struct Takes {
    dir: Arc<Dir>,
}

/// テイクの名前として使える文字列か: アプリが付ける名前 (`<16 進>.<番号>`) の文字だけ。パスにはならない。
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte) || byte == b'.')
}

impl Takes {
    pub(crate) fn open(files: &(impl Files + ?Sized), parent: &Dir) -> std::io::Result<Self> {
        let name = OsStr::new(FOLDER);
        match parent.make(name) {
            Ok(()) => files.sync_dir(parent)?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        Ok(Self {
            dir: Arc::new(parent.enter_exactly(name)?),
        })
    }

    /// 新しいテイクを書き始める。戻ったときには、`about` までディスクに届いている。
    ///
    /// # Errors
    ///
    /// 作れないとき。途中まで作ったものは、残る (消すのは、頼まれたときだけ)。
    pub fn begin<F: Files>(
        &self,
        files: F,
        name: &str,
        about: &About,
    ) -> Result<Writing<F>, TakeError> {
        let shown = self.dir.path().join(name);
        let io = || TakeError::io(shown.clone());
        if !is_name(name) {
            return Err(io()(std::io::ErrorKind::InvalidInput.into()));
        }
        self.dir.make(OsStr::new(name)).map_err(io())?;
        let dir = self.dir.enter_exactly(OsStr::new(name)).map_err(io())?;
        let made = (|| {
            let audio = files.create(&dir, OsStr::new(AUDIO), PRIVATE_FILE)?;
            let log = files.create(&dir, OsStr::new(LOG), PRIVATE_FILE)?;
            Ok((audio, log))
        })();
        let (audio, log) = made.map_err(io())?;
        let mut writing = Writing {
            name: name.to_owned(),
            shown: shown.clone(),
            channels: about.channels.max(1),
            files,
            audio,
            log,
            lines: 0,
            written: 0,
            durable: 0,
            gaps: Vec::new(),
        };
        writing.note(&Line::About(about.clone()))?;
        writing.files.sync(&writing.log).map_err(io())?;
        writing.files.sync_dir(&dir).map_err(io())?;
        writing.files.sync_dir(&self.dir).map_err(io())?;
        Ok(writing)
    }

    fn enter(&self, name: &str) -> Result<Dir, TakeError> {
        let missing = || TakeError::NoSuchTake {
            name: name.to_owned(),
        };
        if !is_name(name) {
            return Err(missing());
        }
        self.dir.enter_exactly(OsStr::new(name)).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                missing()
            } else {
                TakeError::io(self.dir.path().join(name))(error)
            }
        })
    }

    /// 置いてあるもの全部。何も変えない。
    ///
    /// # Errors
    ///
    /// フォルダを読めないとき。テイク 1 つが読めないことは、失敗にしない ([`Listing::unreadable`])。
    pub fn list(&self) -> std::io::Result<Listing> {
        let mut listing = Listing::default();
        for name in self.dir.names()? {
            let Some(name) = name.to_str().filter(|name| is_name(name)) else {
                continue;
            };
            if !self.dir.is_folder(OsStr::new(name)) {
                continue;
            }
            match self.read(name) {
                Ok(take) => listing.takes.push(take),
                Err(error) => listing.unreadable.push(Unreadable {
                    name: name.to_owned(),
                    problem: error.to_string(),
                    bytes: self.enter(name).map_or(0, |dir| size(&dir)),
                }),
            }
        }
        let key = |take: &Stored| (take.about.started_ms, take.name.clone());
        listing.takes.sort_by_key(key);
        listing.unreadable.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(listing)
    }

    /// テイク 1 つの記録を読む。
    ///
    /// # Errors
    ///
    /// ないとき、記録が読めないとき。
    pub fn read(&self, name: &str) -> Result<Stored, TakeError> {
        let dir = self.enter(name)?;
        let shown = || dir.shown(OsStr::new(LOG));
        let damaged = |problem: &str| TakeError::Damaged {
            name: name.to_owned(),
            problem: problem.to_owned(),
        };
        let mut text = Vec::new();
        match dir.find(OsStr::new(LOG), None) {
            Ok(Found::File(file, _)) => {
                let read = file.take(LOG_LIMIT_BYTES).read_to_end(&mut text);
                read.map_err(TakeError::io(shown()))?;
            }
            Ok(Found::Missing) => return Err(damaged("it is missing")),
            Ok(Found::Other(what)) => return Err(damaged(what)),
            Err(error) => return Err(TakeError::io(shown())(error)),
        }
        let mut about = None;
        let mut state = TakeState::Writing;
        let mut frames = 0;
        let mut gaps = Vec::new();
        let mut finished = None;
        for line in lines(&text) {
            match line {
                Line::About(it) => about = about.or(Some(it)),
                Line::Gap(gap) => gap.append(&mut gaps),
                Line::Durable { frames: upto } => frames = frames.max(upto),
                Line::Finished(it) => {
                    frames = it.frames;
                    state = TakeState::Finished;
                    finished = Some(it);
                }
                Line::Published { .. } => state = TakeState::Published,
                Line::Abandoned {} => state = TakeState::Abandoned,
            }
        }
        let about = about.ok_or_else(|| damaged("it does not say what the take is"))?;
        if about.version > TAKE_VERSION {
            return Err(damaged("it was written by a newer aoto"));
        }
        // 記録の言う長さの音が、本当にあるか。
        let bytes_per_frame = BYTES_PER_SAMPLE * u64::from(about.channels.max(1));
        let there = match dir.look(OsStr::new(AUDIO)) {
            Ok(Look::File(stamp)) => stamp.bytes() / bytes_per_frame,
            _ => 0,
        };
        // 欠けの行は、それを含む `durable` より先に届くことがある。
        gaps.retain(|gap| gap.at < frames);
        let missing = finished.iter().flat_map(|it: &Finished| &it.missing);
        missing.for_each(|gap| gap.append(&mut gaps));
        if there < frames {
            // aoto ではない誰かが縮めたか、消したか。あるところまでは使える。
            TakeGap {
                at: there,
                frames: frames - there,
                why: GapReason::Cut,
            }
            .append(&mut gaps);
            frames = there;
        }
        Ok(Stored {
            name: name.to_owned(),
            state,
            frames,
            gaps,
            finished,
            bytes: size(&dir),
            about,
        })
    }

    /// テイクの、使えるところの音を開く。
    ///
    /// # Errors
    ///
    /// 読めないとき。
    pub fn sound(&self, take: &Stored) -> Result<Sound, TakeError> {
        let dir = self.enter(&take.name)?;
        let audio = OsStr::new(AUDIO);
        match dir
            .find(audio, None)
            .map_err(TakeError::io(dir.shown(audio)))?
        {
            Found::File(file, _) => Ok(Sound {
                file,
                channels: take.about.channels,
                rate: take.about.sample_rate,
                frames: take.frames,
            }),
            Found::Missing | Found::Other(_) => Err(TakeError::Damaged {
                name: take.name.clone(),
                problem: "its audio is missing".to_owned(),
            }),
        }
    }

    /// プロジェクトに入ったと書き留める。音は残す。
    ///
    /// # Errors
    ///
    /// 書けないとき。
    pub fn published(
        &self,
        files: &(impl Files + ?Sized),
        name: &str,
        document: &str,
        clip: u64,
    ) -> Result<(), TakeError> {
        let dir = self.enter(name)?;
        let line = Line::Published {
            document: document.to_owned(),
            clip,
        };
        Self::mark(files, &dir, &line)
    }

    /// 頼まれたテイクを捨てる: 捨てると書き留めてから、消す。途中で止まったら、捨てる途中 ([`TakeState::Abandoned`]) として残る。
    ///
    /// # Errors
    ///
    /// ないとき、消せないとき。
    pub fn discard(&self, files: &(impl Files + ?Sized), name: &str) -> Result<(), TakeError> {
        let dir = self.enter(name)?;
        if matches!(dir.look(OsStr::new(LOG)), Ok(Look::File(_))) {
            Self::mark(files, &dir, &Line::Abandoned {})?;
        }
        let io = || TakeError::io(dir.path().to_owned());
        removal::take(files, &self.dir, OsStr::new(name), &dir).map_err(io())?;
        files.sync_dir(&self.dir).map_err(io())
    }

    /// 書き終えたテイクの記録に、1 行足して、届かせる。
    fn mark(files: &(impl Files + ?Sized), dir: &Dir, line: &Line) -> Result<(), TakeError> {
        let log = OsStr::new(LOG);
        let io = || TakeError::io(dir.shown(log));
        let encoded = encode(0, line).map_err(io())?;
        let mut file = dir.open_to_append(log).map_err(io())?;
        ours_alone(&file.metadata().map_err(io())?)
            .map_err(|what| io()(std::io::Error::other(what)))?;
        // 前の行が、書きかけで切れていることがある。改行を先に書いて、くっつかないようにする。
        files
            .write(&mut file, format!("\n{encoded}").as_bytes())
            .map_err(io())?;
        files.sync(&file).map_err(io())
    }
}

/// テイクのフォルダの、ファイルの大きさの合計。
fn size(dir: &Dir) -> u64 {
    let of = |name: &str| match dir.look(OsStr::new(name)) {
        Ok(Look::File(stamp)) => stamp.bytes(),
        _ => 0,
    };
    of(AUDIO).saturating_add(of(LOG))
}

fn encode(index: u64, entry: &Line) -> std::io::Result<String> {
    Ok(format!(
        "{index} {}",
        line(index, &serde_json::to_string(entry)?)
    ))
}

/// 記録の、読める行。
fn lines(text: &[u8]) -> impl Iterator<Item = Line> + '_ {
    text.split(|byte| *byte == b'\n').filter_map(|raw| {
        let raw = std::str::from_utf8(raw).ok()?;
        let (index, rest) = raw.split_once(' ')?;
        let (_, json) = rest.split_once(' ')?;
        let whole = line(index.parse().ok()?, json);
        (whole.trim_end() == rest).then(|| serde_json::from_str(json).ok())?
    })
}

/// 書いている途中のテイク。続きを書けるのは、これを持っている人だけ。
#[derive(Debug)]
pub struct Writing<F> {
    name: String,
    shown: PathBuf,
    channels: u16,
    files: F,
    audio: File,
    log: File,
    lines: u64,
    /// 書いたフレーム数と、届いたと書き留めたフレーム数。
    written: u64,
    durable: u64,
    /// まだ書き留めていない欠け。
    gaps: Vec<TakeGap>,
}

impl<F: Files> Writing<F> {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    fn note(&mut self, entry: &Line) -> Result<(), TakeError> {
        let io = || TakeError::io(self.shown.join(LOG));
        let encoded = encode(self.lines, entry).map_err(io())?;
        self.files
            .write(&mut self.log, encoded.as_bytes())
            .map_err(io())?;
        self.lines += 1;
        Ok(())
    }

    /// 続きの音 (チャンネル交互)。
    ///
    /// # Errors
    ///
    /// 書けないとき。続きは、もう書けない ([`finish`](Self::finish) だけができる)。
    pub fn samples(&mut self, samples: &[f32]) -> Result<(), TakeError> {
        let mut bytes = Vec::with_capacity(samples.len() * 4);
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        self.write(&bytes)?;
        self.written += samples.len() as u64 / u64::from(self.channels);
        Ok(())
    }

    /// 欠けたところ。同じ長さの無音を書く。
    ///
    /// # Errors
    ///
    /// [`samples`](Self::samples) と同じ。
    pub fn gap(&mut self, gap: &TakeGap) -> Result<(), TakeError> {
        static SILENCE: [u8; 64 * 1024] = [0; 64 * 1024];
        gap.append(&mut self.gaps);
        let mut left = gap
            .frames
            .saturating_mul(BYTES_PER_SAMPLE * u64::from(self.channels));
        while left > 0 {
            let some = usize::try_from(left).map_or(SILENCE.len(), |left| left.min(SILENCE.len()));
            self.write(SILENCE.get(..some).unwrap_or_default())?;
            left -= some as u64;
        }
        self.written += gap.frames;
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), TakeError> {
        self.files
            .write(&mut self.audio, bytes)
            .map_err(TakeError::io(self.shown.join(AUDIO)))
    }

    /// 書いた音をディスクに届かせてから、そこまで届いたと書き留めて、それも届かせる。
    ///
    /// # Errors
    ///
    /// 届かせられないとき。届いたと言うのは、前のところまで。
    pub fn checkpoint(&mut self) -> Result<(), TakeError> {
        if self.written == self.durable {
            return Ok(());
        }
        self.files
            .sync(&self.audio)
            .map_err(TakeError::io(self.shown.join(AUDIO)))?;
        for gap in std::mem::take(&mut self.gaps) {
            self.note(&Line::Gap(gap))?;
        }
        self.note(&Line::Durable {
            frames: self.written,
        })?;
        self.files
            .sync(&self.log)
            .map_err(TakeError::io(self.shown.join(LOG)))?;
        self.durable = self.written;
        Ok(())
    }

    /// 届いたと書き留めたフレーム数。
    #[must_use]
    pub const fn durable(&self) -> u64 {
        self.durable
    }

    /// 録り終えたと書き留める。長さは、届いたと書き留めたところまで。`missing` は、録れなかった終わりの部分。
    ///
    /// # Errors
    ///
    /// 書けないとき。テイクは、途中で止まったものとして残る。
    pub fn finish(
        mut self,
        summary: &TakeSummary,
        turns: &[TakeTurn],
        missing: &[TakeGap],
    ) -> Result<(), TakeError> {
        // 失敗したあとの行は、書きかけの行にくっつかないように。
        let io = || TakeError::io(self.shown.join(LOG));
        self.files.write(&mut self.log, b"\n").map_err(io())?;
        self.note(&Line::Finished(Finished {
            frames: self.durable,
            summary: *summary,
            turns: turns.to_vec(),
            missing: missing.to_vec(),
        }))?;
        let io = TakeError::io(self.shown.join(LOG));
        self.files.sync(&self.log).map_err(io)
    }
}
