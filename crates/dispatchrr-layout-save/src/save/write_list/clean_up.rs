//! Cleans up after a save failed at a file on its list.

use std::collections::BTreeMap;

use super::super::put_extras_back::give_name_back;
use super::super::{keep_trying, look_for_temporary_files, unreadable};
use super::{FileToSave, KEEPS_OLD_FILE, ListSave};
use crate::file_change::Found;
use crate::temporary_name::{NEW, OLD, TemporaryName};
use crate::{FailureReason, FileChange, FileSteps, Outcome};

impl<S: FileSteps> ListSave<'_, S> {
    /// Gives each old file in `files` its real name back after a failure. If
    /// the save ends, this function also removes the new files, because there
    /// is no later try.
    pub(super) fn clean_up(&mut self, files: &[FileToSave<'_>], ends: bool) {
        let changes = files.iter().map(|file| (&file.change.name, &file.change));
        let changes: BTreeMap<_, _> = changes.collect();
        let names = changes.keys();
        let folders = names.filter_map(|name| Some((name.parent()?.to_owned(), name)));
        let folders: BTreeMap<_, _> = folders.collect();
        let steps = self.writer.steps;
        let (mut found, result) =
            look_for_temporary_files(steps, &folders.keys().cloned().collect());
        self.not_cleaned_up.extend(result.err());
        found.retain(|file| file.id == self.list.id);
        // The home program cannot find a file that was moved aside. Such a file
        // gets its real name back first.
        found.sort_by_key(|file| file.mark != OLD);

        for file in &found {
            let Some(change) = changes.get(&file.name) else {
                continue;
            };

            let result = match file.mark {
                OLD => self.restore_name(change, file),
                NEW if ends => self.clean_up_new_file(change),
                _ => Ok(()),
            };

            self.not_cleaned_up.extend(result.err());
        }

        // A step can move a file and then fail to flush its folder.
        for (folder, file) in folders {
            if let Err(error) = keep_trying(steps, || steps.flush_folder_of(file)) {
                let outcome = Outcome::StateUnknown(error);
                let reason = FailureReason::NotInPlace(folder, outcome);
                self.not_cleaned_up.push(reason);
            }
        }
    }

    /// Gives `old_file` its real name back if this save or an earlier try moved
    /// the file aside. A move can also stop halfway and leave the file with two
    /// names.
    fn restore_name(
        &mut self,
        change: &FileChange,
        old_file: &TemporaryName,
    ) -> Result<(), FailureReason<S::Error>> {
        // If the save removes a file, the real name stays missing.
        let found = self.look_until(change, |found| {
            let is_removed = change.new.is_none() && found.kept_file == change.old;
            found.name.is_some() || is_removed
        })?;

        // A share can still list a file that was just moved.
        let is_gone = found.kept_file.is_none() && (found.name.is_some() || change.new.is_none());

        if is_gone || (found.kept_file == change.old && is_no_longer_needed(change, &found)) {
            return Ok(());
        }

        // After Dispatch-R gave another program's file its name back, its own
        // new file can have this name.
        if found.name.is_some() && found.kept_file == change.new {
            self.writer.remove(vec![change.kept_file.clone()]);
            return Ok(());
        }

        // Another program wrote to the old file after Dispatch-R replaced it.
        let is_ours = found.name.is_some() && found.name == change.new;

        if is_ours && !change.is_unknown(found.new_file) {
            return self.finish_swap(change);
        }

        // If another program made a file with the real name, that file stays,
        // and `give_name_back` returns an error.
        let left = give_name_back(self.writer.steps, old_file)?;
        self.writer.left_behind.extend(left);
        Ok(())
    }

    /// Removes the new file if its contents match the list. If the old file has
    /// that name after a swap, finishes the swap. Any other file stays and is
    /// listed in `incomplete`.
    fn clean_up_new_file(&mut self, change: &FileChange) -> Result<(), FailureReason<S::Error>> {
        let steps = self.writer.steps;
        let found = keep_trying(steps, || change.find(steps))
            .map_err(|error| FailureReason::Check(unreadable(&change.new_file, error)))?;

        if found.new_file.is_none() {
            return Ok(());
        }

        // After a swap, the old file has the temporary name of the new file. If
        // another program then changed the new file, both files stay.
        let has_old_file = found.new_file == change.old && !change.is_unknown(found.name);
        let has_changed_old_file = found.name == change.new && found.kept_file.is_none();
        let was_swapped = change.old.is_some() && (has_old_file || has_changed_old_file);

        // If the file has the same contents under its real name, nothing is
        // lost.
        if found.new_file == change.new || found.new_file == found.name {
            self.writer.remove(vec![change.new_file.clone()]);
        } else if was_swapped {
            return self.finish_swap(change);
        } else {
            self.incomplete.push(change.new_file.clone());
        }

        Ok(())
    }

    /// Finishes a swap. If another program changed the old file, that file gets
    /// its real name back, and the new file is removed.
    fn finish_swap(&mut self, change: &FileChange) -> Result<(), FailureReason<S::Error>> {
        let steps = self.writer.steps;
        let Err(reason) = self.writer.put_in_place(change, KEEPS_OLD_FILE) else {
            return Ok(());
        };

        let found = keep_trying(steps, || change.find(steps))
            .map_err(|error| FailureReason::Check(unreadable(&change.name, error)))?;
        let has_name_back = change.is_unknown(found.name) && found.kept_file == change.new;

        if !reason.is_change_by_another_program() || !has_name_back {
            return Err(reason);
        }

        self.writer.remove(vec![change.kept_file.clone()]);
        Ok(())
    }
}

/// Returns true if the save removes the file or has replaced it. Another
/// program may have changed the new file since then.
fn is_no_longer_needed(change: &FileChange, found: &Found) -> bool {
    change.new.is_none()
        || (found.name.is_some() && found.name == change.new)
        || (change.is_unknown(found.name) && found.new_file.is_none())
}
