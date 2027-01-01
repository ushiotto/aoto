//! どの依頼 ([`Request`]) も CLI から実行できること (「GUI でできる操作はすべて CLI でもできる」の CLI 側)。
//!
//! [`arguments`] が、依頼の variant 1 つ 1 つを CLI の書き方にする。`Request` や `Command` に variant を足すと、
//! そこがコンパイルできなくなる。依頼の並びを、その書き方で実際に実行し ([`Rig::step`])、1 つごとに次を確かめる:
//!
//! - CLI が読むと、元の依頼に戻る。
//! - `--live` は、アプリが `App::execute` でその依頼を直に実行したのと同じ状態・同じ答えになる。
//!   保存先は別々のフォルダで、ディスクに書いた中身も同じになる。
//! - ファイルモードは、読むだけ・編集なら起動中のアプリと同じ答えになり、再生と文書の操作なら断る。
//! - ファイルモードが書き換えているファイルは、どの依頼のあとも、起動中のアプリがいま保存したら書く中身と
//!   1 バイトも違わない (途中で中身をそろえ直さないので、履歴の食い違いは次の比較で見つかる)。
//! - 失敗した依頼の前後で、文書もディスクのファイルも変わらない。
//!
//! 実行する並びは 2 通り: variant をすべて 1 度は成功させる決まった表 ([`table`]) と、ランダムな並び。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::tests::run_with;
use aoto_app::{App, Document};
use aoto_core::{
    Aftermath, ArpStyle, BandSwitch, ChainPlace, ClipId, ClipParam, ClipRef, CommandClass,
    DeviceKind, Distortion, EmptySlots, Filter, FollowDeed, FollowUnit, Generation, Host, HostRef,
    Instrument, LaunchMode, LaunchQuantize, LineHome, MixParam, NoteTransform, NotesRef, ParamId,
    PlacementsRef, QuantizeGrid, ResumeScope, SatShape, ScaleRoot, ScaleType, SceneDeed,
    SceneFollowUnit, Session,
};
use aoto_file::sounds::Query;
use aoto_file::Progress;
use aoto_ipc::strategies::{
    aim, any_request, ANOTHER_DOCUMENT, AUDIO_DEVICES, CURRENT_DOCUMENT, JOURNALS, MIDI_PORTS,
};
use aoto_ipc::{AudioSettings, HandMove, PreviewChange, RequestClass};
use clap::{CommandFactory, Parser, ValueEnum};
use proptest::prelude::*;

use crate::error::CliError;
use crate::report::failure_report;
use crate::run::{absolute_paths, run_in, Answered, Homes};
use crate::Cli;
use aoto_app::{KeyHome, LibraryHome, SoundHome};
use aoto_core::{Command, MapTargetRef, Revision, TrackRef};
use aoto_ipc::{
    AudioChange, BounceOrder, BounceWhat, BufferChoice, DeviceChoice, DocumentId, Expected,
    ExportFormat, ExportOrder, ExportTail, ExportWhat, FileIdentity, HandGrip, ImportTarget,
    MidiExportOrder, MidiInputs, MidiOrder, MidiWhat, OutlinePart, PresetSeen, RateChoice, Request,
    Response, SeveralOrder, Shown, SliceBy, SliceOrder, SlotRef, SoundCursor, SoundQuery,
    SoundSeen, Spread, TableCutOrder, TableCycle, TableSource,
};
use std::io::Write;
use std::path::{Path, PathBuf};

mod examples;
mod jobs;
mod live;
mod recording;
mod rig;
mod side;
mod stand_ins;
mod step;
mod sweep;
mod versions;
mod words;

pub(crate) use examples::*;
use live::*;
pub(crate) use rig::*;
pub(crate) use side::*;
pub(crate) use stand_ins::*;
pub(crate) use words::*;
