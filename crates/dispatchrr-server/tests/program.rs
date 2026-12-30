//! Runs the real server program and sends requests to it over the network. Each
//! test puts the layout's folder in the data folder.

mod common;
#[path = "common/layout_database.rs"]
mod layout_database;
#[path = "common/server.rs"]
mod server;

use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::time::Duration;

use common::copy_layout;
use dispatchrr_equipment::ItemKeys;
use dispatchrr_inventory::{ItemList, LayoutPart, UnreadablePart};
use dispatchrr_layout_data::SavedChange;
use layout_database::set_up_layout;
use serde_json::json;
use server::{LONGEST_WAIT, Server, TestResult, start, write_install_settings};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

// The server reads the layout again after this time.
const TIME_BETWEEN_READS: Duration = Duration::from_secs(10);

const ITEMS: &str = "/api/v0/equipment/items";

impl Server {
    // The server prints its address before it reads the layout.
    async fn port(&mut self) -> TestResult<u16> {
        let prefix = "http://trains.example:";
        let line = self.wait_for(prefix).await?;
        let (_, end) = line.split_once(prefix).ok_or("the address is missing")?;
        let (port, _) = end.split_once(' ').ok_or("the port is missing")?;
        Ok(port.parse()?)
    }
}

async fn answer_to(port: u16, path: &str, host: &str) -> TestResult<String> {
    let mut browser = TcpStream::connect(("127.0.0.1", port)).await?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    browser.write_all(request.as_bytes()).await?;
    let mut answer = String::new();
    timeout(LONGEST_WAIT, browser.read_to_string(&mut answer)).await??;
    Ok(answer)
}

async fn item_list(port: u16) -> TestResult<ItemList> {
    let answer = answer_to(port, ITEMS, "trains.example").await?;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    let (_, json) = answer.split_once("\r\n\r\n").ok_or("the list is missing")?;
    Ok(serde_json::from_str(json)?)
}

// Waits until the server has given the layout and every item an ID.
#[expect(
    clippy::disallowed_methods,
    reason = "the server does not tell the browser when the list has the IDs"
)]
async fn list_with_ids(port: u16) -> TestResult<ItemList> {
    let wait = async {
        loop {
            let list = item_list(port).await?;

            if list.layout.is_some() {
                return Ok(list);
            }

            sleep(LONGEST_WAIT / 100).await;
        }
    };
    timeout(TIME_BETWEEN_READS + LONGEST_WAIT, wait).await?
}

// TODO: Build the web page in the automatic checks, then test the words on the
// page. If the page is missing, the server answers 404.
async fn check_first_page(port: u16) -> TestResult {
    let answer = answer_to(port, "/", "trains.example").await?;
    let page_or_none = ["HTTP/1.1 200", "HTTP/1.1 404"];
    assert!(
        page_or_none.iter().any(|status| answer.starts_with(status)),
        "{answer}"
    );

    Ok(())
}

// If the server could not read a file twice in a row, it names the file. Here
// it has read the file only once.
fn unnamed(part: LayoutPart) -> UnreadablePart {
    UnreadablePart {
        part,
        file: None,
        has_older_copy: false,
    }
}

#[tokio::test]
async fn the_server_answers_at_its_own_address_only() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let mut server = start(folder.path())?;
    let port = server.port().await?;
    check_first_page(port).await?;

    for path in ["/", ITEMS] {
        let refusal = answer_to(port, path, "attacker.example").await?;
        assert!(refusal.starts_with("HTTP/1.1 403"), "{refusal}");
    }

    Ok(())
}

#[tokio::test]
async fn the_server_stops_if_a_settings_file_has_a_mistake() -> TestResult {
    let cases = [
        (
            "install.toml",
            "port = 8080\nown_adresses = []",
            "install.toml has a mistake in it: TOML parse error at line 2",
        ),
        (
            "layout.toml",
            "label_codes = 'none'\ncopy_number = 'plain'",
            "layout.toml has a mistake in it: line 2: unknown field `copy_number`",
        ),
    ];

    for (file, text, problem) in cases {
        let folder = tempfile::tempdir()?;
        write_install_settings(folder.path())?;
        fs::write(folder.path().join(file), text)?;
        let mut server = start(folder.path())?;
        server.wait_for(problem).await?;
        let status = timeout(LONGEST_WAIT, server.program.wait()).await??;
        assert!(!status.success());
    }

    Ok(())
}

#[tokio::test]
async fn the_server_warns_if_it_cannot_tell_where_its_data_folder_is() -> TestResult {
    let missing = tempfile::tempdir()?.path().join("missing");
    let mut server = start(&missing)?;
    let warning = format!("cannot tell if {} is on this computer", missing.display());
    server.wait_for(&warning).await?;
    server.wait_for("Dispatch-R saves nothing").await?;
    server.wait_for("install.toml").await?;
    Ok(())
}

#[tokio::test]
async fn a_second_server_with_the_same_data_folder_stops() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let mut server = start(folder.path())?;
    server.port().await?;

    let mut second = start(folder.path())?;
    second
        .wait_for("another running Dispatch-R uses this data folder")
        .await?;
    let status = timeout(LONGEST_WAIT, second.program.wait()).await??;
    assert!(!status.success());
    Ok(())
}

// Windows shares each drive under a name such as `C$`. Only an administrator
// can open that share.
#[cfg(windows)]
#[tokio::test]
#[ignore = "to run this test, open the terminal as an administrator"]
async fn the_server_starts_and_warns_if_its_data_is_on_a_network_share() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let path = folder.path().to_str().ok_or("the path is not text")?;
    let share = format!(r"\\localhost\{}", path.replacen(':', "$", 1));

    let mut server = start(share.as_ref())?;
    server.wait_for("that folder is on a network share").await?;
    server.port().await?;

    let mut second = start(share.as_ref())?;
    second
        .wait_for("another running Dispatch-R uses this data folder")
        .await?;
    Ok(())
}

// See ARCH-8 in `docs/REQUIREMENTS.md` for the size of the largest layout.
#[tokio::test]
async fn the_server_logs_and_sends_the_records_of_the_largest_layout() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    copy_layout("mega.jmri", &folder.path().join("layout"))?;
    let mut server = start(folder.path())?;
    let port = server.port().await?;
    server.wait_for("read 13000 cars").await?;
    server.wait_for("read 5000 locomotives").await?;
    server.wait_for("read 5000 DCC records").await?;

    let list = item_list(port).await?;
    let items = list.items.ok_or("the server has no list")?;
    let (cars, locomotives): (Vec<_>, Vec<_>) = items
        .iter()
        .partition(|item| matches!(item.keys, ItemKeys::Car(_)));
    assert_eq!([cars.len(), locomotives.len()], [13_000, 5_000]);
    assert_eq!(list.unreadable, []);

    Ok(())
}

#[tokio::test]
async fn the_log_names_each_file_that_cannot_be_read() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let layout = folder.path().join("layout");
    copy_layout("sample.jmri", &layout)?;

    for file in common::FILES {
        fs::write(layout.join("drive").join(file), "")?;
    }

    let mut server = start(folder.path())?;
    let mut names = vec![
        "OperationsCarRoster.xml",
        "OperationsEngineRoster.xml",
        "OperationsLocationRoster.xml",
        "roster.xml",
    ];

    while !names.is_empty() {
        let line = server.next_line(LONGEST_WAIT).await?;
        names.retain(|name| !line.contains(name));
    }

    Ok(())
}

// In this test, [JMRI](https://www.jmri.org/) is set up to use a folder on
// another computer.
#[tokio::test]
async fn the_log_names_a_folder_on_a_share_that_nobody_approved() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let layout = folder.path().join("layout");
    copy_layout("sample.jmri", &layout)?;
    let settings = "jmri-implementation.user-files=//server.invalid/share/trains";
    fs::write(layout.join(common::SETTINGS), settings)?;
    let mut server = start(folder.path())?;
    server
        .wait_for(r"//server.invalid/share/trains: the network folder \\server.invalid\share")
        .await?;
    Ok(())
}

#[tokio::test]
async fn the_server_checks_the_layouts_settings_and_uses_them() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    copy_layout("sample.jmri", &folder.path().join("layout"))?;
    let settings = "label_codes = { after_road_number = 4 }\ncopy_numbers = 'plain'\n[places.9s9]";
    fs::write(folder.path().join("layout.toml"), settings)?;
    let mut server = start(folder.path())?;
    let port = server.port().await?;
    server
        .wait_for("check layout.toml: the layout has no place with the ID 9s9")
        .await?;
    server.wait_for("read 6 cars").await?;

    // In these settings, each road number ends with a label code. The road
    // numbers in the sample layout have no label codes.
    let list = list_with_ids(port).await?;
    assert_eq!(list.next_code.as_deref(), Some("0001"));
    let items = list.items.ok_or("the server has no list")?;
    // One locomotive has both an equipment record and a DCC record. The list
    // has that locomotive only once.
    assert_eq!(items.len(), 6 + 7);
    // This layout has equipment records of locomotives. A locomotive with only
    // a DCC record then needs no label code. The layout has two of them.
    let needs_code = items.iter().filter(|item| item.needs_label_code);
    assert_eq!(needs_code.count(), items.len() - 2);

    Ok(())
}

#[tokio::test]
async fn a_new_layout_gets_ids_and_the_list_has_them() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    copy_layout("sample.jmri", &folder.path().join("layout"))?;
    let mut server = start(folder.path())?;
    let port = server.port().await?;
    server.wait_for("read 6 cars").await?;
    let items = list_with_ids(port).await?.items;
    let items = items.ok_or("the server has no list")?;
    assert!(items.iter().all(|item| item.id.is_some()));
    Ok(())
}

// Returns the next label code in the first list of a server that cannot write
// in its data folder. At its start, the server writes a file named
// `running.json`. The data folder already has a folder with that name.
async fn next_code_without_saving(data_folder: &Path) -> TestResult<Option<String>> {
    write_install_settings(data_folder)?;
    fs::create_dir(data_folder.join("running.json"))?;
    let settings = "label_codes = { after_road_number = 4 }\ncopy_numbers = 'plain'";
    fs::write(data_folder.join("layout.toml"), settings)?;
    let mut server = start(data_folder)?;
    let port = server.port().await?;
    server.wait_for("read 6 cars").await?;
    Ok(item_list(port).await?.next_code)
}

#[tokio::test]
async fn a_server_that_cannot_save_still_offers_a_code() -> TestResult {
    let folder = tempfile::tempdir()?;
    copy_layout("sample.jmri", &folder.path().join("layout"))?;
    let code = next_code_without_saving(folder.path()).await?;
    assert_eq!(code.as_deref(), Some("0001"));
    Ok(())
}

// The database may have saved changes. The server cannot open it, and cannot
// tell which codes these changes have.
#[tokio::test]
async fn no_code_is_offered_if_the_server_cannot_open_the_database() -> TestResult {
    let folder = tempfile::tempdir()?;
    copy_layout("sample.jmri", &folder.path().join("layout"))?;
    set_up_layout(folder.path(), vec![])?;
    assert_eq!(next_code_without_saving(folder.path()).await?, None);
    Ok(())
}

// The second change is about a car that the layout does not have. The log names
// that car after the list has every saved change.
#[tokio::test]
async fn the_list_has_a_car_that_only_the_database_has() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    copy_layout("sample.jmri", &folder.path().join("layout"))?;
    let new_car = SavedChange {
        type_name: "equipment/add_car".to_owned(),
        record: "3m2vhd6pcfs2e".parse()?,
        was: None,
        now: Some(json!({ "road_name": "ATSF", "road_number": "12345" })),
        is_waiting: true,
    };
    let missing_car = SavedChange {
        type_name: "equipment/change_item".to_owned(),
        record: "3m2vhd6pcfs2f".parse()?,
        was: Some(json!({ "color": "Red" })),
        now: Some(json!({ "color": "Blue" })),
        is_waiting: true,
    };
    set_up_layout(folder.path(), vec![new_car, missing_car])?;

    let mut server = start(folder.path())?;
    let port = server.port().await?;
    let line = "a saved change of the car 3m2vhd6pcfs2f";
    server
        .wait_at_most(TIME_BETWEEN_READS + LONGEST_WAIT, line)
        .await?;
    let items = item_list(port).await?.items;
    let items = items.ok_or("the server has no list")?;
    // The files have 6 cars and 7 locomotives. The saved car is one more.
    assert_eq!(items.len(), 14);
    let is_new = |number: &str| number == "12345";
    let mut numbers = items.iter().map(|item| item.road_number.base.as_str());
    assert!(numbers.any(is_new));
    Ok(())
}

#[tokio::test]
async fn the_server_answers_if_the_layouts_folder_is_missing() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let mut server = start(folder.path())?;
    let port = server.port().await?;
    server.wait_for("layout is missing").await?;
    check_first_page(port).await?;

    let list = item_list(port).await?;
    assert_eq!(list.items, None);
    assert_eq!(list.unreadable, [unnamed(LayoutPart::Folder)]);

    Ok(())
}

// A write-protected folder does not stop the user root, who may run this test.
// A link stops every user, because Dispatch-R never writes through a link.
#[cfg(unix)]
#[tokio::test]
async fn the_server_shows_the_cars_if_it_cannot_write_in_the_folder() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let layout = folder.path().join("layout");
    copy_layout("sample.jmri", &layout)?;
    let elsewhere = folder.path().join("elsewhere");
    fs::create_dir(&elsewhere)?;
    std::os::unix::fs::symlink(&elsewhere, layout.join("dispatch-r"))?;
    let mut server = start(folder.path())?;
    let port = server.port().await?;
    // Either line can come first.
    let mut lines = vec!["dispatch-r is a link", "read 6 cars"];

    while !lines.is_empty() {
        let line = server.next_line(LONGEST_WAIT).await?;
        lines.retain(|words| !line.contains(words));
    }

    let items = item_list(port).await?.items;
    let items = items.ok_or("the server has no list")?;
    assert_eq!(items.len(), 13);
    let backup = answer_to(port, "/api/v0/layout/backup", "trains.example").await?;
    assert!(!backup.contains("failed_tries"), "{backup}");
    assert!(!folder.path().join("layouts").exists());
    Ok(())
}

#[tokio::test]
async fn the_list_names_the_part_that_cannot_be_read() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let layout = folder.path().join("layout");
    copy_layout("sample.jmri", &layout)?;
    fs::write(layout.join("drive").join(common::FILES[3]), "")?;
    let mut server = start(folder.path())?;
    let port = server.port().await?;
    server.wait_for("read 6 cars").await?;

    let list = item_list(port).await?;
    assert_eq!(list.unreadable, [unnamed(LayoutPart::DccRecords)]);

    Ok(())
}

#[tokio::test]
async fn the_server_finds_a_layout_that_appears_later() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let unplugged = folder.path().join("unplugged");
    copy_layout("sample.jmri", &unplugged)?;
    let mut server = start(folder.path())?;
    server.wait_for("layout is missing").await?;

    let layout = folder.path().join("layout");
    fs::rename(unplugged, &layout)?;
    let solved = format!("solved: {} is missing", layout.display());
    server
        .wait_at_most(TIME_BETWEEN_READS + LONGEST_WAIT, &solved)
        .await?;
    server.wait_for("read 6 cars").await?;
    Ok(())
}

#[tokio::test]
async fn the_server_stops_if_another_program_has_its_port() -> TestResult {
    let other_program = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    let port = other_program.local_addr()?.port();
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let file = folder.path().join("install.toml");
    let settings = fs::read_to_string(&file)?;
    fs::write(
        file,
        settings.replace("port = 0", &format!("port = {port}")),
    )?;

    let mut server = start(folder.path())?;

    server
        .wait_for(&format!("Dispatch-R cannot use port {port}"))
        .await?;
    let status = timeout(LONGEST_WAIT, server.program.wait()).await??;
    assert!(!status.success());
    Ok(())
}
