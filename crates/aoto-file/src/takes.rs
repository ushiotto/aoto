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
//! 印のうち、いちばん先のものが、テイクの状態 ([`TakeState`])。状態は、前には戻らない。書いている途中 ([`Writing`]) のものだけが、
//! 続きを書ける: [`Writing::finish`] が使い切る。
//!
//! ```text
//! Writing ──finish──▶ Finished ──(取り込んで参照を足した)──▶ Published
//!    └ 落ちた・書けなくなった: Writing のまま残る。使えるのは、最後の durable まで
//! どの状態からも、頼まれたら Abandoned ──▶ 消える
//! ```
//!
//! # 持ち主
//!
//! テイクを変える (書く・行き先を書き留める・捨てる) には、持ち主 (`Owned`) が要る。テイクのフォルダそのものに掛ける排他 (`flock`)
//! なので、持ち主は、ほかの aoto も含めて 1 人だけで、落ちれば外れる。[`Writing`] は、書いているあいだ持ち続ける: 録っている
//! 途中のテイクは、誰も捨てられない。読むのには要らない。
//!
//! 行き先は 1 つだけ。同じ行き先なら、何度書き留めても同じで、違う行き先は断る ([`TakeError::AlreadyPublished`])。
//!
//! # 壊れた記録
//!
//! - **音の長さを言うのは、記録だけ。** `audio.pcm` が記録より長くても、その先は、届いたと確かめていないので使わない。
//! - **勝手に消さない。** 起動の片付けはここに触らず、取り込んだあとも残す。消すのは [`Takes::discard`] (頼まれたとき) だけ。
//! - 記録の壊れた行は、読み飛ばす。`durable` は通算なので、1 行が欠けても、後ろの行で足りる。欠け (`gap`) は、そうはいかないので、
//!   録り終えた行が全部をもう 1 度持つ。それもないのに、行の番号に穴があれば、そう言う ([`Stored::unexplained`])。

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;

use aoto_core::{GapReason, TakeGap, TakeSummary, TakeTurn};
use serde::{Deserialize, Serialize};

use crate::dir::{ours_alone, Dir, Found, Look, Taken};
use crate::recovery::line;
use crate::{removal, Files, Progress};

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
    /// 欠けたところの全部。録れなかった終わりの部分 (`frames` の先) も。
    pub gaps: Vec<TakeGap>,
}

impl Finished {
    /// 音が `frames` フレームしかなかったときの、終わり。欠けは `gaps`。
    fn cut(&mut self, frames: u64, gaps: &[TakeGap]) {
        self.frames = frames;
        TakeTurn::cut(&mut self.turns, frames);
        self.summary.turns = u32::try_from(self.turns.len()).unwrap_or(u32::MAX);
        self.summary.clip = TakeTurn::pick(&self.turns);
        self.gaps = gaps.to_vec();
    }
}

/// 音が `there` フレームしかなかったときの欠け: そこまでのものと、なくなった残り (`frames` か、いちばん後ろの欠けの終わりまで)。
fn cut_gaps(gaps: &[TakeGap], frames: u64, there: u64) -> Vec<TakeGap> {
    let ends = gaps.iter().map(|gap| gap.at.saturating_add(gap.frames));
    let asked = ends.fold(frames, u64::max);
    let mut kept: Vec<TakeGap> = gaps
        .iter()
        .filter(|gap| gap.at < there)
        .map(|gap| TakeGap {
            frames: gap.frames.min(there - gap.at),
            ..*gap
        })
        .collect();
    kept.push(TakeGap {
        at: there,
        frames: asked.saturating_sub(there),
        why: GapReason::Cut,
    });
    kept
}

/// テイクが入ったところ: 文書と、クリップの ID。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Published {
    pub document: String,
    pub clip: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Line {
    About(About),
    Gap(TakeGap),
    Durable { frames: u64 },
    Finished(Finished),
    Published(Published),
    Abandoned {},
}

/// テイクの状態。後ろのものほど先で、前には戻らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
    /// 記録に穴があり、録り終えた行もない: `gaps` のほかにも、無音で埋めたところがあるかもしれない。
    pub unexplained: bool,
    pub finished: Option<Finished>,
    pub published: Option<Published>,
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
    #[error("there is no take named {name}")]
    NoSuchTake { name: String },
    #[error("take {name}: its log cannot be read ({problem}). Nothing was changed")]
    Damaged { name: String, problem: String },
    #[error("take {name} is still being written or changed. Nothing was changed")]
    Busy { name: String },
    #[error("take {name} is already in clip {} of document {}. Nothing was changed", place.clip, place.document)]
    AlreadyPublished { name: String, place: Published },
    #[error("take {name} is being thrown away. Nothing was changed")]
    Abandoned { name: String },
    /// aoto が作ったのではないものが、テイクのフォルダにある。何も消していない。
    #[error("take {name} was not thrown away: {} is not a file of aoto. Move it away, then discard the take again. Nothing was changed", path.display())]
    Foreign { name: String, path: PathBuf },
    /// **捨てると決めたあと** (書き留めたか、消し始めたか) の失敗。テイクは、もう使えない。
    #[error("take {name} was thrown away, but clearing its folder did not finish ({}: {source}). Discard it again to finish", path.display())]
    Unfinished {
        name: String,
        path: PathBuf,
        source: std::io::Error,
    },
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

/// テイク 1 つの持ち主。これを持っている人だけが、テイクを変えられる (モジュールの説明の「持ち主」)。
#[derive(Debug)]
struct Owned {
    name: String,
    /// 排他は、このフォルダを閉じると外れる。
    dir: Dir,
}

impl Owned {
    fn claim(name: &str, dir: Dir) -> Result<Self, TakeError> {
        let shown = dir.path().to_owned();
        // 取れなくても、共有は残っていることがある ([`Dir::claim`])。`Owned` を先に作って、どの道でも外す。
        let owned = Self {
            name: name.to_owned(),
            dir,
        };
        match owned.dir.claim().map_err(TakeError::io(shown))? {
            Taken::Yes => Ok(owned),
            Taken::Busy => Err(TakeError::Busy {
                name: name.to_owned(),
            }),
        }
    }

    /// 書き終えたテイクの記録に、1 行足して、届かせる。
    fn mark(&self, files: &(impl Files + ?Sized), line: &Line) -> Result<(), TakeError> {
        let log = OsStr::new(LOG);
        let io = || TakeError::io(self.dir.shown(log));
        let encoded = encode(0, line).map_err(io())?;
        let mut file = self.dir.open_to_append(log).map_err(io())?;
        ours_alone(&file.metadata().map_err(io())?)
            .map_err(|what| io()(std::io::Error::other(what)))?;
        // 前の行が、書きかけで切れていることがある。改行を先に書いて、くっつかないようにする。
        files
            .write(&mut file, format!("\n{encoded}").as_bytes())
            .map_err(io())?;
        files.sync(&file).map_err(io())
    }
}

/// 手放したら、すぐに次の持ち主が取れる: 録り終えたテイクは、書く側が手放した直後に、取り込む側が (待たずに) 押さえる。
impl Drop for Owned {
    fn drop(&mut self) {
        self.dir.unlock();
    }
}

/// 取り込むために押さえたテイク ([`Takes::hold`])。持っているあいだ、捨てることも、行き先を変えることも、ほかの誰にもできない。
/// だから、記録を読むのは押さえたときの 1 度だけで、確定するときに「読んだときと同じものか」を確かめ直さなくてよい。
#[derive(Debug)]
pub struct Hold {
    owned: Owned,
    take: Stored,
}

impl Hold {
    #[must_use]
    pub const fn take(&self) -> &Stored {
        &self.take
    }

    /// 使えるところの音を開く。
    ///
    /// # Errors
    ///
    /// 読めないとき。
    pub fn sound(&self) -> Result<Sound, TakeError> {
        let (dir, take, audio) = (&self.owned.dir, &self.take, OsStr::new(AUDIO));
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

    /// プロジェクトに入ったと書き留めて、手放す。音は残す。もう同じところに入っていれば、何もしない。
    ///
    /// # Errors
    ///
    /// 書けないとき、別のところに入っているとき。
    pub fn published(
        self,
        files: &(impl Files + ?Sized),
        document: &str,
        clip: u64,
    ) -> Result<(), TakeError> {
        let place = Published {
            document: document.to_owned(),
            clip,
        };
        match self.take.published {
            Some(before) if before == place => Ok(()),
            Some(place) => Err(TakeError::AlreadyPublished {
                name: self.take.name,
                place,
            }),
            None => self.owned.mark(files, &Line::Published(place)),
        }
    }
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
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => return Err(error),
            // もうあっても、作った人が書き出す前に止まったのかもしれない。
            _ => files.sync_dir(parent)?,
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
        let owned = Owned::claim(name, dir)?;
        let made = (|| {
            let audio = files.create(&owned.dir, OsStr::new(AUDIO), PRIVATE_FILE)?;
            let log = files.create(&owned.dir, OsStr::new(LOG), PRIVATE_FILE)?;
            Ok((audio, log))
        })();
        let (audio, log) = made.map_err(io())?;
        let mut writing = Writing {
            owned,
            shown: shown.clone(),
            channels: about.channels.max(1),
            files,
            audio,
            log,
            lines: 0,
            written: 0,
            durable: 0,
            gaps: Vec::new(),
            failed: false,
        };
        writing.note(&Line::About(about.clone()))?;
        writing.files.sync(&writing.log).map_err(io())?;
        writing.files.sync_dir(&writing.owned.dir).map_err(io())?;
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

    /// 置いてあるもの全部。何も変えない。記録をすべて読むので、時間がかかる。
    ///
    /// # Errors
    ///
    /// フォルダを読めないとき、やめると言われたとき。テイク 1 つが読めないことは、失敗にしない ([`Listing::unreadable`])。
    pub fn list(&self, progress: &Progress) -> std::io::Result<Listing> {
        let mut listing = Listing::default();
        for name in self.dir.names()? {
            if progress.is_cancelled() {
                return Err(std::io::Error::other("cancelled"));
            }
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
        Self::read_in(&self.enter(name)?, name)
    }

    fn read_in(dir: &Dir, name: &str) -> Result<Stored, TakeError> {
        let shown = || dir.shown(OsStr::new(LOG));
        let damaged = |problem: &str| TakeError::Damaged {
            name: name.to_owned(),
            problem: problem.to_owned(),
        };
        let mut text = Vec::new();
        match dir.find(OsStr::new(LOG), None) {
            // 途中までを読んで済ませると、行き先の印を見落とす。
            Ok(Found::File(_, found)) if found.len() > LOG_LIMIT_BYTES => {
                return Err(damaged("it is too long"));
            }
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
        let mut finished: Option<Finished> = None;
        let mut published = None;
        // 書き手の行には、続きの番号がある。飛んでいたら、あいだの行が読めなかった。
        let (mut next, mut hole) = (0, false);
        for (index, line) in lines(&text) {
            if !matches!(line, Line::Published(_) | Line::Abandoned {}) {
                hole |= index > next;
                next = next.max(index.saturating_add(1));
            }
            match line {
                Line::About(it) => about = about.or(Some(it)),
                Line::Gap(gap) => gap.append(&mut gaps),
                Line::Durable { frames: upto } => frames = frames.max(upto),
                Line::Finished(it) => {
                    state = state.max(TakeState::Finished);
                    finished = Some(it);
                }
                Line::Published(it) => {
                    state = state.max(TakeState::Published);
                    published = published.or(Some(it));
                }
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
        if let Some(it) = &finished {
            frames = it.frames;
            gaps.clone_from(&it.gaps);
        } else {
            // 欠けの行は、それを含む `durable` より先に届くことがある。
            gaps.retain(|gap| gap.at < frames);
        }
        if there < frames {
            // aoto ではない誰かが縮めたか、消したか。あるところまでは使える。
            gaps = cut_gaps(&gaps, frames, there);
            frames = there;
            if let Some(it) = &mut finished {
                it.cut(there, &gaps);
            }
        }
        Ok(Stored {
            name: name.to_owned(),
            state,
            frames,
            gaps,
            unexplained: hole && finished.is_none(),
            finished,
            published,
            bytes: size(dir),
            about,
        })
    }

    fn own(&self, name: &str) -> Result<Owned, TakeError> {
        Owned::claim(name, self.enter(name)?)
    }

    /// 取り込むために、テイクを押さえて、記録を読む。長い記録では時間がかかる。
    ///
    /// # Errors
    ///
    /// ないとき、記録が読めないとき、まだ書いている人がいるとき、捨てる途中のとき。
    pub fn hold(&self, name: &str) -> Result<Hold, TakeError> {
        let owned = self.own(name)?;
        let take = Self::read_in(&owned.dir, name)?;
        if take.state == TakeState::Abandoned {
            return Err(TakeError::Abandoned { name: take.name });
        }
        Ok(Hold { owned, take })
    }

    /// 頼まれたテイクを捨てる。先に見て (消してよいものだけか)、捨てると書き留めて、消す。
    ///
    /// 書き留めたあとの失敗は、断りではない ([`TakeError::Unfinished`]): テイクはもう使えず、もう 1 度頼むと続きから片づく。
    ///
    /// # Errors
    ///
    /// 何も変えずに断るのは、ないとき、まだ書いている人がいるとき、aoto のものでないものがあるとき、書き留められないとき。
    pub fn discard(&self, files: &(impl Files + ?Sized), name: &str) -> Result<(), TakeError> {
        let owned = self.own(name)?;
        removal::may_take(&owned.dir).map_err(|(part, source)| {
            let path = part.map_or_else(
                || owned.dir.path().to_owned(),
                |part| owned.dir.shown(&part),
            );
            match source {
                Some(source) => TakeError::Io { path, source },
                None => TakeError::Foreign {
                    name: name.to_owned(),
                    path,
                },
            }
        })?;
        let unfinished = |source| TakeError::Unfinished {
            name: name.to_owned(),
            path: owned.dir.path().to_owned(),
            source,
        };
        if matches!(owned.dir.look(OsStr::new(LOG)), Ok(Look::File(_))) {
            if let Err(error) = owned.mark(files, &Line::Abandoned {}) {
                // 行は書けて、届かせられなかっただけかもしれない。
                let read = Self::read_in(&owned.dir, name);
                return Err(match (read, error) {
                    (Ok(take), TakeError::Io { source, .. })
                        if take.state == TakeState::Abandoned =>
                    {
                        unfinished(source)
                    }
                    (_, error) => error,
                });
            }
        }
        removal::take(files, &self.dir, OsStr::new(name), &owned.dir).map_err(unfinished)?;
        files.sync_dir(&self.dir).map_err(unfinished)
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

/// 記録の、読める行と、その番号。
fn lines(text: &[u8]) -> impl Iterator<Item = (u64, Line)> + '_ {
    text.split(|byte| *byte == b'\n').filter_map(|raw| {
        let raw = std::str::from_utf8(raw).ok()?;
        let (index, rest) = raw.split_once(' ')?;
        let (_, json) = rest.split_once(' ')?;
        let index = index.parse().ok()?;
        let whole = line(index, json);
        let entry = (whole.trim_end() == rest).then(|| serde_json::from_str(json).ok())??;
        Some((index, entry))
    })
}

/// 書いている途中のテイク。続きを書けるのは、これを持っている人だけ。
#[derive(Debug)]
pub struct Writing<F> {
    owned: Owned,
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
    /// 書けなかったことがある。どこまで書けたか分からないので、続きは書かない。
    failed: bool,
}

impl<F: Files> Writing<F> {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.owned.name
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
        self.once(|this| this.write(&bytes))?;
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
            self.once(|this| this.write(SILENCE.get(..some).unwrap_or_default()))?;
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

    /// 書く。1 度でも失敗したら、そのあとは何もせずに断る。
    fn once(
        &mut self,
        write: impl FnOnce(&mut Self) -> Result<(), TakeError>,
    ) -> Result<(), TakeError> {
        if self.failed {
            let why = std::io::Error::other("an earlier write failed");
            return Err(TakeError::io(self.shown.clone())(why));
        }
        let done = write(self);
        self.failed = done.is_err();
        done
    }

    /// 書いた音をディスクに届かせてから、そこまで届いたと書き留めて、それも届かせる。
    ///
    /// # Errors
    ///
    /// 届かせられないとき。届いたと言うのは、前のところまで。
    pub fn checkpoint(&mut self) -> Result<(), TakeError> {
        self.once(Self::settle)
    }

    fn settle(&mut self) -> Result<(), TakeError> {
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

    /// 録り終えたと書き留める。長さは、届いたと書き留めたところまで。`gaps` は、欠けたところの全部。
    ///
    /// # Errors
    ///
    /// 書けないとき。テイクは、途中で止まったものとして残る。
    pub fn finish(
        mut self,
        summary: &TakeSummary,
        turns: &[TakeTurn],
        gaps: &[TakeGap],
    ) -> Result<(), TakeError> {
        // 失敗したあとの行は、書きかけの行にくっつかないように。
        let io = || TakeError::io(self.shown.join(LOG));
        self.files.write(&mut self.log, b"\n").map_err(io())?;
        self.note(&Line::Finished(Finished {
            frames: self.durable,
            summary: *summary,
            turns: turns.to_vec(),
            gaps: gaps.to_vec(),
        }))?;
        let io = TakeError::io(self.shown.join(LOG));
        self.files.sync(&self.log).map_err(io)
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::{Owned, Sound, TakeError};
    use crate::assets::{prepare_take, Task};
    use crate::dir::Dir;
    use crate::{AssetFolder, Disk, Held, Progress, LOCK_WAIT};

    #[test]
    fn a_take_longer_than_an_asset_is_refused_before_anything_is_copied() {
        let dir = std::env::temp_dir().join(format!("aoto-take-long-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let audio = dir.join("audio.pcm");
        std::fs::write(&audio, [0; 64]).expect("write");
        let sound = Sound {
            file: std::fs::File::open(&audio).expect("open"),
            channels: 2,
            rate: 48_000,
            frames: aoto_core::MAX_ASSET_BYTES / 8,
        };
        let folder = AssetFolder::of_project(&dir.join("song.aoto")).expect("folder");
        let progress = Progress::default();
        let task = Task {
            files: Disk,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let error = prepare_take(task, &folder, Held::default(), sound, "x.wav");
        let error = error.map(drop).expect_err("too long");
        assert!(error.to_string().contains("more than the limit"), "{error}");
        assert!(!folder.path().exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 子プロセスが、開いているものの写しをまだ持っていても、手放したテイクは、すぐに次の持ち主が取れる (#462)。
    #[test]
    fn a_take_let_go_is_free_even_while_a_child_still_holds_a_copy() {
        let dir = std::env::temp_dir().join(format!("aoto-take-child-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("take")).expect("dir");
        let folder = Dir::open(&dir).expect("open");
        let enter = || folder.enter_exactly(OsStr::new("take")).expect("enter");
        let writer = Owned::claim("take", enter()).expect("the writer");
        let written = writer.dir.copy_of_a_child();
        // 断られた人の、確かめるために開いたものの写しも、あとの人を止めない。
        let late = enter();
        let refused = late.copy_of_a_child();
        let error = Owned::claim("take", late).map(drop).expect_err("written");
        assert!(matches!(error, TakeError::Busy { .. }), "{error}");
        drop(writer);
        Owned::claim("take", enter()).expect("free as soon as the writer lets go");
        drop((written, refused));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
