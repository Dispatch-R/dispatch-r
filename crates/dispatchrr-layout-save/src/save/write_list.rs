//! Goes through the list of files of one save. If an earlier try stopped
//! partway, the next try starts at the first file again and finishes the work.
//!
//! TODO: Clean up after a save that failed. An earlier try can have moved a
//! later file of the list aside. Give that file its real name back, because the
//! home program cannot find it. If the save ends, also remove the new files.

use std::path::{Component, Path, PathBuf};

use dispatchrr_core::PermanentId;

use super::{Writer, changed, check_for_a_while, keep_trying, unreadable};
use crate::file_change::Found;
use crate::save_note::change_with_temporary_names;
use crate::temporary_name::{NEW, temporary_name};
use crate::{
    FailureReason, FileChange, FileFingerprint, FileList, FileSteps, ListOutcome, ListedFile,
    Outcome, UsedPath,
};

/// Each old file keeps a temporary name until the next save, because another
/// program may still write to the file.
const KEEPS_OLD_FILE: bool = true;

/// Saves the files on the list one by one. Each old file is copied into the
/// backup folder first. If a save stopped partway, call this function again
/// with the same list and a new `spare_id`.
pub fn write_list<S: FileSteps>(
    steps: &S,
    list: &FileList,
    spare_id: PermanentId,
) -> ListOutcome<S::Error> {
    let mut save = ListSave {
        list,
        spare_id,
        writer: Writer::new(steps, list.id),
        incomplete: Vec::new(),
    };
    let result = save.run();

    ListOutcome {
        result,
        left_behind: save.writer.left_behind,
        incomplete: save.incomplete,
    }
}

/// One file of the list. `copy` is the path of its backup.
struct FileToSave<'a> {
    change: FileChange,
    contents: Option<&'a [u8]>,
    copy: PathBuf,
}

impl<'a> FileToSave<'a> {
    fn new(list: &FileList, position: usize, file: &'a ListedFile) -> Self {
        let contents = file.new.as_deref();
        let new = contents.map(FileFingerprint::of);
        Self {
            change: change_with_temporary_names(&file.path, list.id, file.old, new, KEEPS_OLD_FILE),
            contents,
            copy: list.backup_folder.join(backup_name(position, &file.path)),
        }
    }
}

struct ListSave<'a, S: FileSteps> {
    list: &'a FileList,
    spare_id: PermanentId,
    writer: Writer<'a, S>,
    incomplete: Vec<PathBuf>,
}

impl<S: FileSteps> ListSave<'_, S> {
    fn run(&mut self) -> Result<(), FailureReason<S::Error>> {
        let list = self.list;
        let files = list.files.iter().enumerate();
        let files: Vec<_> = files
            .map(|(position, file)| FileToSave::new(list, position, file))
            .collect();

        for file in &files {
            self.write(file)?;
        }

        // Another program may have changed a file that this save already wrote.
        let saved = files.into_iter().map(|file| file.change);
        let saved = saved.map(|change| UsedPath::File(change.name, change.new));
        check_for_a_while(self.writer.steps, &saved.collect::<Vec<_>>())
    }

    fn write(&mut self, file: &FileToSave<'_>) -> Result<(), FailureReason<S::Error>> {
        let change = &file.change;
        let found = self.look(change)?;

        if change.has_only_new_file(&found) {
            return self
                .writer
                .steps
                .flush_folder_of(&change.name)
                .map_err(|error| {
                    FailureReason::NotInPlace(change.name.clone(), Outcome::StateUnknown(error))
                });
        }

        if change.may_have_half_a_file(&found) {
            return Err(FailureReason::Check(changed(&change.name)));
        }

        if found.name.is_some() && found.name == change.old {
            self.copy_old_file(file)?;
        }

        if let Some(contents) = file.contents
            && change.needs_new_file(&found)
        {
            self.prepare_new_file(change, contents)?;
        }

        self.writer.put_in_place(change, KEEPS_OLD_FILE)
    }

    /// Reads the file and its temporary files. If another program is saving the
    /// file, the function waits a few seconds for the program to finish.
    fn look(&self, change: &FileChange) -> Result<Found, FailureReason<S::Error>> {
        let steps = self.writer.steps;
        let find = || {
            change
                .find(steps)
                .map_err(|error| FailureReason::Check(unreadable(&change.name, error)))
        };
        let look = || {
            let found = find()?;
            // Right after a swap, a share can report that no file has the old
            // file's temporary name.
            let is_in_place = found.name == change.new && !change.has_only_new_file(&found);

            if is_in_place || change.needs_new_file(&found) {
                Ok(found)
            } else {
                Err(FailureReason::Check(changed(&change.name)))
            }
        };

        // If the file has neither the old nor the new contents,
        // `FileChange::make` stops the save. If a file was moved aside, `make`
        // first puts it back under its real name.
        keep_trying(steps, look).or_else(|_| find())
    }

    fn copy_old_file(&mut self, file: &FileToSave<'_>) -> Result<(), FailureReason<S::Error>> {
        let steps = self.writer.steps;
        let FileToSave { change, copy, .. } = file;
        let has_copy = || {
            let contents = steps.read(copy)?;
            let is_copy = contents.as_deref().map(FileFingerprint::of) == change.old;

            if is_copy {
                steps.flush_folder_of(copy)?;
            }

            Ok(is_copy)
        };
        let has_copy = keep_trying(steps, has_copy)
            .map_err(|error| FailureReason::Check(unreadable(copy, error)))?;

        if !has_copy {
            return self.writer.copy_old_file(change, Some(copy));
        }

        // If an earlier try stopped, the copy can still have two names.
        self.writer
            .remove(vec![temporary_name(copy, self.list.id, NEW)]);
        Ok(())
    }

    /// Makes sure that the whole new file is on the disk under its temporary
    /// name. If an earlier try left other contents there, that file gets
    /// another temporary name.
    fn prepare_new_file(
        &mut self,
        change: &FileChange,
        contents: &[u8],
    ) -> Result<(), FailureReason<S::Error>> {
        let steps = self.writer.steps;
        let spare_name = temporary_name(&change.name, self.spare_id, NEW);
        let mut is_incomplete = false;
        let look = || {
            match steps.read(&change.new_file)? {
                None => Ok(false),
                // The earlier try may have stopped before the disk had the
                // whole file.
                Some(found) if found == contents => {
                    steps.write_again(&change.new_file, contents).map(|()| true)
                }
                Some(_) => {
                    is_incomplete = true;
                    steps.move_aside(&change.new_file, &spare_name)?;
                    Ok(false)
                }
            }
        };
        let is_written = keep_trying(steps, look)
            .map_err(|error| FailureReason::NotWritten(change.new_file.clone(), error))?;

        if is_incomplete {
            self.incomplete.push(spare_name);
        }

        if is_written {
            return Ok(());
        }

        self.writer.write_in_full(&change.new_file, contents)
    }
}

/// Returns the name of the copy in the backup folder. A path that leaves the
/// layout's folder would also leave the backup folder. The copy then gets a
/// folder of its own.
fn backup_name(position: usize, path: &Path) -> PathBuf {
    let is_plain = |part: &Component<'_>| matches!(part, Component::Normal(_));
    let parts = path.components();

    if parts.clone().all(|part| is_plain(&part)) {
        return path.to_owned();
    }

    let folder = PathBuf::from(format!("other-folder-{position}"));
    folder.join(parts.filter(is_plain).collect::<PathBuf>())
}
