//! 画面と CLI からの依頼に答え、CLI から来た変更を画面に知らせる。

use std::time::Duration;

use aoto_app::Order;
use aoto_ipc::{
    ExternalChange, Failure, Numbered, ReadAnswer, Refusal, Request, RequestClass, SendTurn,
    SoundsSeen, Windowed,
};
use tauri::{Emitter, Manager};

use crate::state::AppState;
use crate::{closing, deck, jobs, report};

/// 保存を頼んだ接続が、書き終わるのを待つ時間。
const SAVE_PATIENCE: Duration = Duration::from_secs(1);

/// GUI からも CLI からも、すべての操作は必ずここを通る。
///
/// 音声の設定が変わっていたら、`app` の錠を放したあとで設定ファイルに書き、答えの音声の状態を、書いたあとのものにする
/// (書けなかったら、その注意が入る)。
pub fn handle(
    state: &AppState,
    request: &Request,
    from: jobs::From,
) -> Result<Numbered, aoto_app::Error> {
    in_turn(state, request, from, None, None)
}

/// [`handle`]。画面が送った順 `turn` が分かっていれば、もう止めた音を出す依頼と、設定を前のものに戻す依頼を断る ([`crate::silence`])。
/// `tell` は、あとから足すもののない変更を、音声ファイルを見る前に画面に知らせる口。
fn in_turn(
    state: &AppState,
    request: &Request,
    from: jobs::From,
    turn: Option<&SendTurn>,
    tell: Option<&dyn Fn(Numbered)>,
) -> Result<Numbered, aoto_app::Error> {
    if let Some(turn) = turn {
        state.silence.heard(turn);
    }
    let from_window = from == jobs::From::Window;
    // 開く・取り戻すファイルは、錠を取る前に読む: 答えないドライブで、止まるのはこの依頼だけ。
    let ahead = state.app().ahead(request);
    let look = |look| crate::looking::within_limit(&state.looking, look);
    let fetched = ahead.map(|ahead| ahead.read_by(look));
    let saving;
    let mut whole = false;
    let (view, shown) = {
        let mut app = state.app();
        turn.map_or(Ok(()), |turn| state.silence.in_time(turn))?;
        // 止める・頭出しする前に届いていた動きは、その前のもの。
        let (after, applied) = state.play_before(&mut app, request).unzip();
        let order = Order::with(after.as_ref().unwrap_or(request), fetched);
        let mut started = None;
        let view = app.run(order).map(|view| {
            if let Ok(view) = &view {
                state.job_started(view, request, from);
                started = view.started;
                whole = view.started.is_none() && view.audio.is_none();
            }
            view
        });
        saving = started.and_then(|job| state.asks_for_save(&app.app, job));
        drop(app);
        applied.map(deck::Applied::told);
        // 画面は、絵だけを受け取る ([`Given::Read`])。音が多いと、絵のたびに、すべてのファイルを見ることになる。
        let picture = from_window
            && matches!(
                request,
                Request::SampleOutline { .. } | Request::TableOutline { .. }
            );
        if picture {
            (view.without_look(), false)
        } else {
            (view, from_window)
        }
    };
    // 答えないドライブで待つのは、頼んだ CLI だけ。画面には、変わったことを先に知らせる。始まっただけのものと、このあとで音声の状態を
    // 足すものは、済んでから。表示を写すのは、錠を放してから: 大きな曲では、写すだけで時間がかかる。
    if let Some(tell) = tell.filter(|_| whole) {
        if let Some(view) = view.for_others() {
            tell(state.seeing.finish(view));
        }
    }
    let waited = saving.is_some();
    if let Some(asked) = saving {
        // ふつうの保存は、すぐに済む: 答えは、済んだもの。済まなければ、始まったとだけ答える (画面も CLI も、仕事として待つ)。
        // 始めたときの文書の音は、そのあとで見る: 答えないドライブから逃げる保存の答えを、そのドライブに待たせない。
        if let Some(saved) = state.wait_for_save(&asked, SAVE_PATIENCE) {
            return saved;
        }
    }
    // 画面には、ドライブの答えを待たせない。CLI には、いつも見終えたものを返す。
    let mut view = if shown {
        state.seeing.finish(view)
    } else {
        view.wait()
    }?;
    if waited {
        view = view.with_saving(state.app().app.saving());
    }
    if matches!(request, Request::MidiSend { .. }) {
        // 流したものが割り当てを動かすなら、答える前に当てる: 続けて `show` すれば、もう動いている。
        state.play_deck();
    }
    if let Some(report) = view.audio_mut() {
        if state.save_preferences() {
            report.status = state.audio().status();
        }
    }
    Ok(view)
}

/// 通った依頼が、アプリを終えるものか。終えるのは、終える依頼 ([`Request::Quit`]) が通ったときだけ:
/// 保存していない変更があるのに、捨てると書いていない依頼は、`App::execute` が断っている。
pub fn ends_the_app<T, E>(request: &Request, result: &Result<T, E>) -> bool {
    matches!(request, Request::Quit { .. }) && result.is_ok()
}

/// 画面への答え。`turn` は、画面が送った順。通らなかった理由は、CLI への応答と同じ種類つきの断り (`{"kind":"stale","message":"…"}`) にする。
/// 画面は、種類で反応を選ぶ (前提が違っていたら読み直す。文面は読まない)。
pub fn answer(
    state: &AppState,
    request: &Request,
    turn: Option<&SendTurn>,
) -> Result<Numbered, Refusal> {
    in_turn(state, request, jobs::From::Window, turn, None)
        .map_err(|error| aoto_app::refusal(&error))
}

/// 画面への答え。波形の絵には、表示の全体を付けない。
#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Given {
    View(Box<Windowed>),
    Read(Box<ReadAnswer>),
}

/// 画面からの依頼 `run` を、待ってよいスレッドで進める。
///
/// `async` でない Tauri のコマンドは、アプリのメインスレッドで動く。答えは、使っている音をディスクで見てから返す (`Withheld::wait`)
/// ので、答えないドライブでは、`App` の錠が空いていても、窓もメニューも止まる。`async` にするだけでも足りない: コアの数しかない
/// スレッドで待つので、それだけの依頼が止まれば、次の依頼は始まらない。ここの待ってよいスレッドは、512 まで増える。
///
/// CLI の依頼も、メインスレッドの外 (接続ごとのスレッド) で、同じ [`handle`] を通る。
pub async fn apart<T: Send + 'static>(
    run: impl FnOnce() -> Result<T, Refusal> + Send + 'static,
) -> Result<T, Refusal> {
    let done = tauri::async_runtime::spawn_blocking(run).await;
    done.unwrap_or_else(|error| {
        // 途中で落ちた。どこまで進んだかは、分からない。
        Err(Refusal::from(&Failure::OutcomeUnknown {
            message: error.to_string(),
        }))
    })
}

/// 画面からの依頼を実行する。画面がクリップを読んだら、画面はそれを開いている: 次に読むまで、それが変わったら、答えにも知らせにも
/// 新しい中身を付ける。
pub fn give(
    state: &AppState,
    request: &Request,
    turn: Option<&SendTurn>,
) -> Result<Given, Refusal> {
    let view = answer(state, request, turn)?;
    Ok(match request {
        Request::SampleOutline { .. } | Request::TableOutline { .. } => {
            Given::Read(Box::new(ReadAnswer::from(view.into_view())))
        }
        Request::ClipDetail { .. } | Request::LineDetail { .. } => {
            Given::View(Box::new(state.opened().read(view)))
        }
        // 持っていない曲があれば、画面はこれで読み直す: いつもすべてを付ける。
        Request::Show => Given::View(Box::new(state.opened().read_all(view))),
        _ => Given::View(Box::new(state.for_window(view))),
    })
}

/// CLI からの依頼を実行して、応答を返す。それで変わったことは、`tell` に 1 度だけ渡す ([`reaches_the_window`])。たいていは、CLI が
/// 音声ファイルを見終えるより先: 答えないドライブで CLI が待っていても、画面は、変わったことを知っている。
///
/// 終える依頼が通ったら、応答を接続に書き終えてから `end` を 1 度呼ぶ (渡すのは、最後まで書けたか)。読まない相手を
/// 待つのは `aoto_ipc::Limits::write_timeout` (2 秒) まで: そのときも終える (終えてよいことは、もう決まっている)。
/// CLI は、途中で切れた応答を応答として扱わず、「結果は分からない」と言う (`aoto_ipc::call`)。
pub fn reply_to_cli(
    state: &AppState,
    request: &Request,
    tell: impl Fn(Numbered),
    end: impl FnOnce(bool) + Send + 'static,
) -> aoto_ipc::Reply {
    let told = std::cell::Cell::new(false);
    let first = |view| {
        told.set(true);
        tell(view);
    };
    let first = reaches_the_window(request).then_some(&first as &dyn Fn(Numbered));
    let result = in_turn(state, request, jobs::From::Cli, None, first);
    let reply = aoto_ipc::Reply::new(aoto_app::answer(result.as_deref()));
    if ends_the_app(request, &result) {
        return reply.then(end);
    }
    let late = result.ok().filter(|view| view.started.is_none());
    if let Some(view) = late.filter(|_| reaches_the_window(request) && !told.get()) {
        tell(view);
    }
    reply
}

/// 返ってきた `Server` を持っているあいだ、待ち受けが続く。
pub fn serve_cli(handle_: tauri::AppHandle) -> Option<aoto_ipc::Server> {
    let path = aoto_ipc::socket_path();
    let result = aoto_ipc::serve(&path, move |request: Request| {
        let app = handle_.clone();
        let tell = |view| tell_window(&handle_, view, request.clone());
        reply_to_cli(
            &handle_.state::<AppState>(),
            &request,
            tell,
            move |complete| {
                if !complete {
                    report(format_args!(
                        "the command line did not read the whole answer to its quit request"
                    ));
                }
                closing::end_the_process(&app);
            },
        )
    });
    match result {
        Ok(server) => Some(server),
        Err(e) => {
            report(format_args!("cli connection disabled: {e}"));
            None
        }
    }
}

/// 「まだ見ている途中」と答えた音声ファイルの状態が見えたことを、画面に知らせる ([`crate::seeing`])。
pub fn tell_sounds_seen(handle: &tauri::AppHandle, seen: &SoundsSeen) {
    if let Err(e) = handle.emit("sounds_seen", seen) {
        report(format_args!("could not notify the window: {e}"));
    }
}

/// CLI から来た依頼 `request` で変わったことを、画面に知らせるか。読むだけの依頼と、アプリを終える依頼は知らせない。仕事を始めただけのときも
/// 知らせない (仕事の結果は、終わったときに知らせる: [`jobs`])。
fn reaches_the_window(request: &Request) -> bool {
    match request.class() {
        // 音声の設定が変わったことは、`audio_changed` で届く (状態が変わるたびに。画面の外からでも、ひとりでにでも)。
        // ライブラリは文書の外で、画面にはまだ出ない。
        RequestClass::Read
        | RequestClass::Check
        | RequestClass::Settings
        | RequestClass::Library => false,
        RequestClass::Command(_) | RequestClass::Document => {
            !matches!(request, Request::Quit { .. })
        }
    }
}

/// 画面の外で変わったことを、画面に知らせる ([`reaches_the_window`])。
pub fn notify_window(handle: &tauri::AppHandle, view: Numbered, request: Request) {
    if view.started.is_none() && reaches_the_window(&request) {
        tell_window(handle, view, request);
    }
}

/// 画面の外で変わったあとの表示を、そうした依頼と一緒に、画面に渡す。
pub fn tell_window(handle: &tauri::AppHandle, view: Numbered, request: Request) {
    let view = handle.state::<AppState>().for_window(view);
    let change = ExternalChange { view, request };
    if let Err(e) = handle.emit("external_change", change) {
        report(format_args!("could not notify the window: {e}"));
    }
}
