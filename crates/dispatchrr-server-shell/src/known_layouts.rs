//! Finds the database that belongs to a layout's folder. Each layout has its
//! own folder in the data folder. The name of that folder is the layout's ID,
//! and the layout's database is in it. A note beside the database lists each
//! path where the layout has been.
//!
//! Each save gets a random number, the save mark. The note has the save mark of
//! the last copy that Dispatch-R wrote into the layout's folder. The note also
//! has the time of the last contact with the folder. See section 8 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.
//!
//! TODO: read the notes when the server starts. Until then, the server cannot
//! find the database of a layout.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use dispatchrr_core::PermanentId;
use dispatchrr_layout_data::SaveMark;
use serde::{Deserialize, Serialize};
use time::UtcDateTime;

use crate::data_folder::replace_file;
use crate::layout_access::make_folders;

const ALL_LAYOUTS: &str = "layouts";
const NOTE_NAME: &str = "folder.json";
const DATABASE_NAME: &str = "layout.sqlite3";

/// A layout that has a note in the data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownLayout {
    id: PermanentId,
    folder: PathBuf,
    note: Note,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    locations: Vec<PathBuf>,
    mark_of_last_copy: Option<[u8; 16]>,
    // This time is in seconds since the start of 1970.
    last_contact: Option<i64>,
}

impl KnownLayout {
    /// Reads the note of every layout in the data folder.
    ///
    /// # Errors
    ///
    /// Returns an error if a note cannot be read.
    pub fn all(data_folder: &Path) -> io::Result<Vec<Self>> {
        let folders = match fs::read_dir(data_folder.join(ALL_LAYOUTS)) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            folders => folders?,
        };

        let mut layouts = Vec::new();

        for entry in folders {
            layouts.extend(Self::read(entry?.path())?);
        }

        Ok(layouts)
    }

    // Dispatch-R makes the folder, writes the note, and then makes the
    // database. If Dispatch-R stops before it writes the note, the folder is
    // empty.
    fn read(folder: PathBuf) -> io::Result<Option<Self>> {
        let name = folder.file_name().and_then(|name| name.to_str());

        let Some(id) = name.and_then(|name| name.parse().ok()) else {
            return Ok(None);
        };

        let file = folder.join(NOTE_NAME);

        let text = match fs::read(&file) {
            Err(error)
                if error.kind() == ErrorKind::NotFound
                    && !folder.join(DATABASE_NAME).try_exists()? =>
            {
                return Ok(None);
            }
            text => text.map_err(|error| with_path(&file, &error))?,
        };

        let note =
            serde_json::from_slice(&text).map_err(|error| with_path(&file, &error.into()))?;
        Ok(Some(Self { id, folder, note }))
    }

    /// Adds a path to the note of a layout, and removes that path from every
    /// other note. Call this function before you make the layout's database.
    /// The next start can then find the database.
    ///
    /// # Errors
    ///
    /// Returns an error if a note cannot be read or written. If the disk fails
    /// at the end of a write, the file may already hold the change.
    pub fn open_at(data_folder: &Path, id: PermanentId, location: &Path) -> io::Result<Self> {
        let (known, others): (Vec<_>, Vec<_>) = Self::all(data_folder)?
            .into_iter()
            .partition(|layout| layout.id == id);

        // If two notes had the same path, the next start could open the wrong
        // database. In a container, every layout has the path `/layout`.
        for mut other in others.into_iter().filter(|other| other.was_at(location)) {
            let mut note = other.note.clone();
            note.locations.retain(|known| known != location);
            other.write(note)?;
        }

        let mut layout = match known.into_iter().next() {
            Some(layout) if layout.was_at(location) => return Ok(layout),
            Some(layout) => layout,
            None => Self::new(data_folder, id)?,
        };

        let mut note = layout.note.clone();
        note.locations.push(location.to_owned());
        layout.write(note)?;
        Ok(layout)
    }

    fn new(data_folder: &Path, id: PermanentId) -> io::Result<Self> {
        let all_layouts = data_folder.join(ALL_LAYOUTS);
        let folder = all_layouts.join(id.to_string());
        make_folders(&[all_layouts, folder.clone()])?;
        let note = Note::default();
        Ok(Self { id, folder, note })
    }

    /// The ID of the layout.
    pub fn id(&self) -> PermanentId {
        self.id
    }

    /// The path of the layout's database.
    pub fn database_file(&self) -> PathBuf {
        self.folder.join(DATABASE_NAME)
    }

    /// True if the note of this layout has the path.
    pub fn was_at(&self, location: &Path) -> bool {
        self.note.locations.iter().any(|known| known == location)
    }

    /// The save mark of the last copy that Dispatch-R wrote into the layout's
    /// folder.
    pub fn mark_of_last_copy(&self) -> Option<SaveMark> {
        self.note.mark_of_last_copy.map(SaveMark)
    }

    /// Changes the save mark in the note. Call this function after each copy
    /// into the layout's folder.
    ///
    /// # Errors
    ///
    /// Returns an error if the note cannot be written. If the disk fails at the
    /// end of the write, the file may already hold the change.
    pub fn set_mark_of_last_copy(&mut self, mark: SaveMark) -> io::Result<()> {
        let mut note = self.note.clone();
        note.mark_of_last_copy = Some(mark.0);
        self.write(note)
    }

    /// The time when this computer last read the layout's folder without an
    /// error.
    pub fn last_contact(&self) -> Option<UtcDateTime> {
        UtcDateTime::from_unix_timestamp(self.note.last_contact?).ok()
    }

    /// Changes the time of the last contact in the note. While Dispatch-R has
    /// the layout open, call this function every few minutes, each time after a
    /// read of the layout's folder that worked.
    ///
    /// # Errors
    ///
    /// Returns an error if the note cannot be written. If the disk fails at the
    /// end of the write, the file may already hold the change.
    pub fn set_last_contact(&mut self, time: UtcDateTime) -> io::Result<()> {
        let mut note = self.note.clone();
        note.last_contact = Some(time.unix_timestamp());
        self.write(note)
    }

    fn write(&mut self, note: Note) -> io::Result<()> {
        let path = self.folder.join(NOTE_NAME);
        write_note(&path, &note).map_err(|error| with_path(&path, &error))?;
        self.note = note;
        Ok(())
    }
}

fn write_note(path: &Path, note: &Note) -> io::Result<()> {
    let text = serde_json::to_vec(note)?;
    replace_file(path, &text)
}

fn with_path(file: &Path, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", file.display()))
}
