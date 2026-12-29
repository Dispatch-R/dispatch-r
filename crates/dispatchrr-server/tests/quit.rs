//! Runs the real server program, asks it to quit, and looks at the layout's
//! folder. Windows has no signal that asks a program to quit.

#![cfg(unix)]

mod common;
#[path = "../../dispatchrr-server-shell/tests/common/folder_contents.rs"]
mod folder_contents;
#[path = "common/layout_database.rs"]
mod layout_database;
#[path = "common/server.rs"]
mod server;

use std::fs;

use common::copy_layout;
use dispatchrr_layout_data::{LayoutDatabase, SaveMark};
use folder_contents::contents;
use layout_database::{LAYOUT_ID, allow_changes, set_up_layout};
use server::{LONGEST_WAIT, Server, TestResult, start, write_install_settings};
use tokio::process::Command;
use tokio::time::timeout;

// Reads the log up to the line with `words`. Nobody has asked the server to
// quit yet.
async fn wait_while_running(server: &mut Server, words: &str) -> TestResult {
    loop {
        let line = server.next_line(LONGEST_WAIT).await?;
        assert!(!line.contains("quits after the last copy"), "{line}");

        if line.contains(words) {
            return Ok(());
        }
    }
}

// Ctrl+C sends the signal `INT`. The command `docker stop` sends `TERM`.
async fn send(signal: &str, server: &mut Server) -> TestResult {
    let id = server.program.id().ok_or("the server stopped too early")?;
    let mut kill = Command::new("kill");
    let status = kill.args(["-s", signal, &id.to_string()]).status().await?;
    assert!(status.success());
    Ok(())
}

async fn wait_for_end(mut server: Server) -> TestResult {
    let status = timeout(LONGEST_WAIT, server.program.wait()).await??;
    assert!(status.success(), "{status}");
    Ok(())
}

#[tokio::test]
async fn without_the_setting_the_folder_stays_the_same_byte_for_byte() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let layout = folder.path().join("layout");
    copy_layout("sample.jmri", &layout)?;
    let before = contents(&layout)?;

    let mut server = start(folder.path())?;
    wait_while_running(&mut server, "Dispatch-R only reads the folder").await?;
    send("TERM", &mut server).await?;
    wait_for_end(server).await?;
    assert_eq!(contents(&layout)?, before);
    Ok(())
}

// The first start has the setting but no database.
#[tokio::test]
async fn a_new_layout_opens_and_its_own_files_stay_the_same() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    allow_changes(folder.path())?;
    let layout = folder.path().join("layout");
    copy_layout("sample.jmri", &layout)?;
    let before = contents(&layout)?;

    let mut server = start(folder.path())?;
    wait_while_running(&mut server, "the layout is open for changes").await?;
    assert!(layout.join("dispatch-r/in-use.json").exists());
    send("TERM", &mut server).await?;
    wait_for_end(server).await?;

    let mut after = contents(&layout)?;
    after.retain(|path, _| !path.starts_with(layout.join("dispatch-r")));
    assert_eq!(after, before);
    Ok(())
}

#[tokio::test]
async fn a_layout_that_is_set_up_has_a_copy_after_the_server_stops() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let layout = folder.path().join("layout");
    copy_layout("sample.jmri", &layout)?;
    let before = contents(&layout)?;
    set_up_layout(folder.path(), vec![])?;

    let mut server = start(folder.path())?;
    wait_while_running(&mut server, "the layout is open for changes").await?;
    assert!(layout.join("dispatch-r/in-use.json").exists());
    send("INT", &mut server).await?;
    wait_for_end(server).await?;

    let mut after = contents(&layout)?;
    let copy = after.remove(&layout.join("dispatch-r/layout-1.sqlite3"));
    after.remove(&layout.join("dispatch-r"));
    assert_eq!(after, before);

    let file = folder.path().join("copy.sqlite3");
    fs::write(&file, copy.ok_or("the copy is missing")?)?;
    let copy = LayoutDatabase::open_copy(&file, LAYOUT_ID.parse()?)?;
    assert_eq!(copy.save_mark()?, Some(SaveMark([1; 16])));
    Ok(())
}

// The first copy fails, because a folder already has the name of its file.
#[tokio::test]
async fn a_last_copy_that_fails_ends_the_server_with_an_error() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let layout = folder.path().join("layout");
    copy_layout("sample.jmri", &layout)?;
    fs::create_dir_all(layout.join("dispatch-r/layout-1.sqlite3.new"))?;
    set_up_layout(folder.path(), vec![])?;

    let mut server = start(folder.path())?;
    wait_while_running(&mut server, "the layout is open for changes").await?;
    send("INT", &mut server).await?;
    server.wait_for("the last changes have no copy").await?;
    let status = timeout(LONGEST_WAIT, server.program.wait()).await??;
    assert_eq!(status.code(), Some(1));
    Ok(())
}

// The folder has the mark of another install. The server waits 25 seconds to
// see if that mark changes. The second signal comes during that wait.
#[tokio::test]
async fn a_second_signal_ends_the_wait() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    allow_changes(folder.path())?;
    let layout = folder.path().join("layout");
    copy_layout("sample.jmri", &layout)?;
    fs::create_dir(layout.join("dispatch-r"))?;
    let mark = r#"{"install":{"id":"1","name":"Laptop"},"refresh":"1"}"#;
    fs::write(layout.join("dispatch-r/in-use.json"), mark)?;
    let before = contents(&layout)?;

    let mut server = start(folder.path())?;
    wait_while_running(&mut server, "read 6 cars").await?;
    send("TERM", &mut server).await?;
    server.wait_for("quits after the last copy").await?;
    send("INT", &mut server).await?;
    server.wait_for("did not wait for the last copy").await?;
    wait_for_end(server).await?;
    assert_eq!(contents(&layout)?, before);
    Ok(())
}
