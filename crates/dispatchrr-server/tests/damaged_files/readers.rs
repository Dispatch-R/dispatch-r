//! Lists the functions that read saved files. Each function has an example
//! file. The tests of the database are in `database.rs`. The test of the
//! running mark is in `main.rs`, because its reader needs a mark that the test
//! has claimed.

use std::error::Error;
use std::path::Path;
use std::{fmt, fs, str};

use dispatchrr_equipment_server::read_settings;
use dispatchrr_layout_save::SaveNote;
use dispatchrr_server_shell::in_use_mark::{InUseMark, Install};
use dispatchrr_server_shell::install_settings::read_install_settings;
use dispatchrr_server_shell::known_layouts::KnownLayout;
use dispatchrr_server_shell::layout_access::LayoutAccess;
use dispatchrr_server_shell::sign_ins::SignIns;
use jmri_records::{ProfileFolders, read_cars, read_locations, read_locomotives, read_roster};
use tempfile::tempdir;

pub type Answer = Result<(), Box<dyn Error>>;

/// Describes a function that reads one type of file.
#[derive(Clone, Copy)]
pub struct Reader {
    file: &'static str,
    /// Holds the contents of a good file.
    pub example: &'static [u8],
    /// This value is true if a good file always ends with the same character
    /// (such as `}`).
    pub has_an_end: bool,
    pub read: fn(&[u8]) -> Answer,
}

impl fmt::Debug for Reader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the reader of {}", self.file)
    }
}

macro_rules! sample_file {
    ($path:literal) => {
        include_bytes!(concat!(
            "../../../jmri-records/tests/layouts/sample.jmri/",
            $path
        ))
    };
}

pub const CAR_FILE: &[u8] = sample_file!("operations/OperationsCarRoster.xml");

/// Lists the readers.
pub fn readers() -> Vec<Reader> {
    let mut readers = files_of_the_home_program();
    readers.extend(files_of_dispatch_r());
    readers.push(Reader {
        file: "a track plan",
        example: include_bytes!("../../../omrif/tests/plans/siding.omrif"),
        has_an_end: true,
        read: |contents| finish(omrif::read_plan(contents)),
    });
    readers
}

fn files_of_the_home_program() -> Vec<Reader> {
    vec![
        Reader {
            file: "OperationsCarRoster.xml",
            example: CAR_FILE,
            has_an_end: true,
            read: |contents| finish(read_cars(contents)),
        },
        Reader {
            file: "OperationsEngineRoster.xml",
            example: sample_file!("operations/OperationsEngineRoster.xml"),
            has_an_end: true,
            read: |contents| finish(read_locomotives(contents)),
        },
        Reader {
            file: "OperationsLocationRoster.xml",
            example: sample_file!("operations/OperationsLocationRoster.xml"),
            has_an_end: true,
            read: |contents| finish(read_locations(contents)),
        },
        Reader {
            file: "roster.xml",
            example: sample_file!("roster.xml"),
            has_an_end: true,
            read: |contents| finish(read_roster(contents)),
        },
        Reader {
            file: "profile.properties",
            example: b"# Sample\njmri-implementation.user-files=home\\:Club\\u0020Files\n",
            has_an_end: false,
            // One file has shared settings, and another file has the settings
            // for one computer. Both files have the same format, so this
            // example is used for both.
            read: |contents| finish(ProfileFolders::from_properties(contents, Some(contents))),
        },
    ]
}

fn files_of_dispatch_r() -> Vec<Reader> {
    vec![
        Reader {
            file: "the settings of a layout",
            example: b"label_codes = { after_road_number = 4 }\ncopy_numbers = 'plain'\n\
                [places.1]\nrole = 'layout'\n[places.3s1]\nlabel_codes = 'none'\n",
            has_an_end: false,
            read: |contents| finish(read_settings(str::from_utf8(contents)?)),
        },
        Reader {
            file: "install.toml",
            example: b"port = 8080\nown_addresses = ['localhost']\n\
                local_networks = ['2001:db8::/32']\nlayout_folder = '/trains'\n",
            has_an_end: false,
            read: |contents| finish(read_install_settings(str::from_utf8(contents)?)),
        },
        Reader {
            file: "a save note",
            example: br#"{"id": "2222222222222", "files": [{"name": "cars.xml",
                "new_file": "cars.xml.new", "kept_file": "cars.xml.old", "old": null,
                "new": "0460624f02e98dcd9fbf9bc65b2cc85bd87bd65333e6d2e989032784e5c9f89e",
                "copy": null, "is_kept": false}], "changes": [{"car": "SP 1234"}]}"#,
            has_an_end: true,
            read: |contents| finish(serde_json::from_slice::<SaveNote>(contents)),
        },
        Reader {
            file: "sign-ins.json",
            example: br#"{"sign_ins": [{"id": "3jzfcijpj2z2c", "name": "Club computer",
                "kind": "shared_computer", "permissions": ["everything"]}]}"#,
            has_an_end: true,
            read: |contents| {
                in_folder("sign-ins.json", contents, |folder| {
                    finish(SignIns::open(folder))
                })
            },
        },
        Reader {
            file: "folder.json",
            example: br#"{"locations": ["/trains/club"], "last_contact": 1797000000,
                "mark_of_last_copy": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]}"#,
            has_an_end: true,
            read: read_folder_note,
        },
        Reader {
            file: "in-use.json",
            example: br#"{"install": {"id": "shop", "name": "Shop computer"},
                "refresh": "0123456789abcdef"}"#,
            has_an_end: true,
            read: read_in_use_mark,
        },
    ]
}

pub fn finish<T, E: Error + 'static>(result: Result<T, E>) -> Answer {
    result?;
    Ok(())
}

/// Writes the contents to a file called `name` in a new folder. Then it calls
/// `read` with the path of the folder.
fn in_folder(name: &str, contents: &[u8], read: impl FnOnce(&Path) -> Answer) -> Answer {
    let folder = tempdir()?;
    let file = folder.path().join(name);
    fs::create_dir_all(file.parent().ok_or("the file has no folder")?)?;
    fs::write(file, contents)?;
    read(folder.path())
}

fn read_folder_note(contents: &[u8]) -> Answer {
    in_folder("layouts/3lzy4tq2wsk2b/folder.json", contents, |folder| {
        for layout in KnownLayout::all(folder)? {
            layout.last_contact();
        }

        Ok(())
    })
}

fn read_in_use_mark(contents: &[u8]) -> Answer {
    in_folder("dispatch-r/in-use.json", contents, |folder| {
        let install = Install {
            id: "shop".to_owned(),
            name: "Shop computer".to_owned(),
        };
        let access = LayoutAccess::new(folder.to_owned(), Vec::new());
        finish(InUseMark::new(access, install).check())
    })
}
