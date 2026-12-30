//! マクロの編集。

use crate::command::family::Macros;
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::{HostRef, IdAllocator, MacroRef, Ref};
use crate::macros::Macro;
use crate::parameters::ParamValue;
use crate::project::Project;

impl Project {
    pub(super) fn plan_macros(
        &self,
        command: Macros<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Macros::MacroAdd { track, rack, name } => self.rechain(*track, *rack, |own| {
                own.macros.push(Macro {
                    id: ids.allocate()?,
                    name: name.clone().unwrap_or_default(),
                    value: 0.0,
                    targets: Vec::new(),
                });
                Ok(())
            }),
            Macros::MacroRemove { track, r#macro } => {
                let (rack, at) = self.macro_position(*track, *r#macro)?;
                self.rechain(*track, rack, |own| {
                    own.macros.remove(at);
                    Ok(())
                })
            }
            Macros::MacroRename {
                track,
                r#macro,
                name,
            } => self.reknob(*track, *r#macro, |own| {
                own.name.clone_from(name);
                Ok(())
            }),
            Macros::MacroMap {
                track,
                r#macro,
                device,
                param,
                from,
                to,
            } => {
                let (_, _, found) = self.device_position(*track, *device)?;
                self.reknob(*track, *r#macro, |own| {
                    own.map(found, *param, (*from, *to))?;
                    Ok(())
                })
            }
            Macros::MacroUnmap {
                track,
                r#macro,
                device,
                param,
            } => {
                let (_, _, found) = self.device_position(*track, *device)?;
                self.reknob(*track, *r#macro, |own| {
                    own.unmap(found.id, *param)?;
                    Ok(())
                })
            }
            Macros::MacroSet {
                track,
                r#macro,
                value,
            } => self.turn_macro(*track, *r#macro, *value),
        }
    }

    /// マクロ 1 つを `edit` で書き換える変更。
    fn reknob(
        &self,
        track: HostRef,
        r#macro: MacroRef,
        edit: impl FnOnce(&mut Macro) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (rack, at) = self.macro_position(track, r#macro)?;
        self.rechain(track, rack, |own| {
            own.macros.get_mut(at).map_or(Ok(()), edit)
        })
    }

    /// マクロを `value` まで回す変更。先は、`device-set-param` で 1 つずつ回したのと同じ。値の同じ先も並べる: 続けて回した段が、いつも
    /// 同じつまみの集まりになって、まとまる。
    fn turn_macro(
        &self,
        track: HostRef,
        r#macro: MacroRef,
        value: f32,
    ) -> Result<Vec<Change>, CommandError> {
        let own = self.find_macro(track, r#macro)?;
        own.check_value(value)?;
        // -0.0 は 0.0 にする (`crate::ParamDescriptor::canonical` と同じ理由)。
        let after = value + 0.0;
        let mut changes = vec![Change::MacroValue {
            track_id: self.chain(track)?.id,
            macro_id: own.id,
            before: own.value,
            after,
        }];
        for target in &own.targets {
            let device = Ref::Id { id: target.device };
            let turned = ParamValue::Number(target.at(after));
            changes.extend(self.turn_param(track, device, target.param, turned)?);
        }
        Ok(changes)
    }
}
