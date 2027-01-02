//! 編集を実行して、書き留める。

use crate::{App, Error};
use aoto_core::{Command, CommandClass, Hand, Position};
use aoto_file::recovery::Entry;

use crate::writing::Touching;
use aoto_ipc::{Expected, Heard};

impl App {
    /// 編集を 1 つ実行して、書き留める。
    pub(crate) fn edit(&mut self, command: Command) -> Result<(), Error> {
        self.edit_with(Entry::Dispatch {
            command,
            gesture: None,
        })
    }

    /// 編集 `commands` を、1 つのまとまりとして実行して、記録に書き留める (Undo の 1 段)。
    pub(crate) fn edit_together(&mut self, commands: Vec<Command>) -> Result<(), Error> {
        self.edit_with(Entry::Batch {
            commands,
            gesture: None,
        })
    }

    pub(crate) fn edit_with(&mut self, entry: Entry) -> Result<(), Error> {
        self.change(aoto_ipc::Expected::NOTHING, entry, None)
            .map(|_| ())
    }

    /// `entry` を実行して、編集なら書き留める。返すのは、その前の履歴の位置。`pressed` は、パッドで押した時刻。
    ///
    /// 触っているつまみのうち、これが終わらせるものは、先に書く。これが断られたら、それも、なかったことにする。
    pub(crate) fn change(
        &mut self,
        expected: aoto_ipc::Expected,
        entry: Entry,
        pressed: Option<u64>,
    ) -> Result<Position, Error> {
        self.document.expect(expected)?;
        let (commands, gesture) = match &entry {
            Entry::Dispatch { command, gesture } => (std::slice::from_ref(command), gesture),
            Entry::Batch { commands, gesture } => (commands.as_slice(), gesture),
            // 依頼ではないので、手を終わらせない。
            Entry::Draw { .. }
            | Entry::Perform { .. }
            | Entry::Draft { .. }
            | Entry::Noted { .. }
            | Entry::DraftNotes { .. }
            | Entry::Saving { .. }
            | Entry::Saved { .. } => (&[][..], &None),
        };
        let retimes = |own: &Command| {
            matches!(
                own,
                Command::ArrangeInsertTime { .. } | Command::ArrangeDeleteTime { .. }
            )
        };
        if self.performing.is_live() && commands.iter().any(retimes) {
            return Err(Error::TimeUnderPerformance);
        }
        let edits = commands.iter().all(|own| own.class() == CommandClass::Edit);
        self.expect_edits(expected, commands)?;
        // 先に置いたら、revision が進む。頼んだ人が見ていたものと同じことは、もう確かめた。
        let expected = if edits && self.settle_before(commands) {
            aoto_ipc::Expected::NOTHING
        } else {
            expected
        };
        let going = self.going.of(&self.assets_of().shown());
        self.document.bar(going);
        let held = self.hold_for(commands, gesture.as_deref());
        let since = self.document.session().position();
        let done = self.expect_edits(expected, commands).and_then(|()| {
            let launches = self.sound.launches(&self.document);
            match (&entry, pressed) {
                (Entry::Dispatch { command, .. }, Some(at)) => {
                    self.document.press(command, at, &launches)?;
                }
                (Entry::Dispatch { command, gesture }, None) => {
                    (self.document).dispatch(command, gesture.as_deref(), &launches)?;
                }
                (Entry::Batch { commands, gesture }, _) => {
                    (self.document).transact(commands, gesture.as_deref(), &launches)?;
                }
                (Entry::Draw { lines }, _) => self.document.draw(lines, &launches)?,
                // 編集ではない。
                (
                    Entry::Draft { .. }
                    | Entry::DraftNotes { .. }
                    | Entry::Saving { .. }
                    | Entry::Saved { .. },
                    _,
                ) => {}
                (Entry::Noted { noted }, _) => self.document.note(noted, &launches)?,
                (Entry::Perform { performed, lines }, _) => {
                    self.document.perform(performed, lines, &launches)?;
                }
            }
            Ok(())
        });
        if let Err(error) = done {
            self.give_back(held);
            return Err(error);
        }
        if let Some(running) = &mut self.jobs.running {
            running.named.note(self.document.session().project());
        }
        if commands.contains(&Command::TransportStop) {
            self.sound.hush();
        }
        let mut entries = self.keep(held);
        entries.extend(edits.then_some(entry));
        self.journal(&entries);
        Ok(since)
    }

    /// [`Request::Dispatch`](aoto_ipc::Request::Dispatch)
    pub(crate) fn dispatch(
        &mut self,
        (command, gesture): (&Command, Option<&str>),
        expected: Expected,
        pressed: Option<u64>,
        heard: Option<&Heard>,
    ) -> Result<(), Error> {
        let entry = Entry::Dispatch {
            command: command.clone(),
            gesture: gesture.map(str::to_owned),
        };
        let since = self.change(expected, entry, pressed)?;
        let touching = Touching::now(gesture, std::slice::from_ref(command));
        self.turn_knobs(touching, since);
        self.after_touching(touching, since, heard);
        Ok(())
    }

    /// [`Request::Batch`](aoto_ipc::Request::Batch)
    pub(crate) fn batch(
        &mut self,
        (commands, gesture): (&[Command], Option<&str>),
        expected: Expected,
        heard: Option<&Heard>,
    ) -> Result<(), Error> {
        let entry = Entry::Batch {
            commands: commands.to_vec(),
            gesture: gesture.map(str::to_owned),
        };
        let since = self.change(expected, entry, None)?;
        let touching = Touching::now(gesture, commands);
        self.turn_knobs(touching, since);
        self.after_touching(touching, since, heard);
        Ok(())
    }

    /// [`Request::Touch`](aoto_ipc::Request::Touch)
    pub(crate) fn touch(
        &mut self,
        touching: Touching<'_>,
        expected: Expected,
        heard: Option<&Heard>,
    ) -> Result<(), Error> {
        let commands = touching.commands;
        self.check_moves(commands, touching.moves)?;
        let since = if commands.is_empty() {
            self.document.session().position()
        } else {
            let entry = Entry::Batch {
                commands: commands.to_vec(),
                gesture: touching.gesture.map(str::to_owned),
            };
            self.change(expected, entry, None)?
        };
        self.turn_knobs(touching, since);
        self.after_touching(touching, since, heard);
        self.take_touched(touching);
        Ok(())
    }

    /// 動いた手は、しまってある値のところで止まっても、線からつまみを取る。値を変えた手は、編集がもう取っている: 取っていないのは、
    /// まとめて送られた中の、値の変わらなかったもの ([`Hand::moved`])。
    fn take_touched(&mut self, touching: Touching<'_>) {
        let moved = |own: &&Hand| {
            touching
                .moves
                .iter()
                .any(|at| at.command == own.command + 1)
        };
        let hands = self.document.session().hands().iter();
        let hands: Vec<Hand> = hands.filter(moved).copied().collect();
        self.document.take_over(&hands);
    }
}
