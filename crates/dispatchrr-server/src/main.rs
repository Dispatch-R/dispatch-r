//! Starts the Dispatch-R server. The server reads its settings from the files
//! `install.toml` and `layout.toml` in the data folder. It then opens the
//! layout and sends the web page and the list of cars and locomotives to
//! browsers.

// The workspace sets this too. Repeating it here keeps the rule if this crate's
// Cargo.toml stops using the workspace lints.
#![forbid(unsafe_code)]

use std::error::Error;
use std::fmt::Display;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::{env, fs, io};

use dispatchrr_equipment::LayoutSettings;
use dispatchrr_equipment_server::read_settings;
use dispatchrr_jmri_storage::JmriStorage;
use dispatchrr_server::answers::answer_to;
use dispatchrr_server::inventory::Inventory;
use dispatchrr_server::layout_refresh::start_refreshing;
use dispatchrr_server::open_layout::OpenLayout;
use dispatchrr_server::quit::{asked_to_quit, finish_saving};
use dispatchrr_server_shell::backup_report::{BackupReport, back_up_now};
use dispatchrr_server_shell::data_folder::{DataFolderPlace, data_folder_warning};
use dispatchrr_server_shell::install_settings::read_install_settings;
use dispatchrr_server_shell::layout_access::LayoutAccess;
use dispatchrr_server_shell::layout_saver::{LayoutSaver, new_id_maker};
use dispatchrr_server_shell::open_layout::DatabaseFolders;
use dispatchrr_server_shell::prepared_answer::prepared_answer;
use dispatchrr_server_shell::request_address::request_address;
use dispatchrr_server_shell::running_mark::{RunningMark, RunningMarkError};
use dispatchrr_server_shell::shared_database::SharedDatabase;
use dispatchrr_server_shell::web_page::web_page;
use dispatchrr_server_shell::web_server::serve;
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../dispatchrr-web/dist/public"]
#[allow_missing = true]
struct Page;

#[tokio::main]
async fn main() -> ExitCode {
    start_log();

    if let Err(problem) = run().await {
        tracing::error!("{problem}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

fn start_log() {
    let log = tracing_subscriber::fmt();
    #[cfg(feature = "markers")]
    let log = log
        .with_max_level(tracing::Level::TRACE)
        .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE);
    log.init();
}

async fn run() -> Result<(), Box<dyn Error>> {
    let data_folder = env::args_os()
        .nth(1)
        .ok_or("usage: dispatchrr-server DATA_FOLDER")?;
    let data_folder = PathBuf::from(data_folder);

    let running_mark = claim_data_folder(&data_folder)?;

    let settings = read_file(&data_folder.join("install.toml"), read_install_settings)?;
    let layout_settings = read_layout_settings(&data_folder.join("layout.toml"))?;

    let listener = listen(settings.port)?;

    if Page::iter().next().is_none() {
        tracing::warn!(
            "the web page is missing from this program; build the page, then build the server again"
        );
    }

    log_addresses(&listener, &settings.plain_http.own_addresses)?;

    // TODO: Let a person approve a network share. See section 2 of
    // `docs/architecture/0006-reading-and-saving-a-layout.md`.
    let access = LayoutAccess::new(settings.layout_folder, vec![]);
    // TODO: Add settings for the values of `JmriStorage`.
    // [JMRI](https://www.jmri.org) can save settings that apply to only one
    // computer. It can also save a path that starts with a prefix, such as
    // `home:`. If a layout uses either one, the server needs these values.
    let layout = OpenLayout::new(Box::new(JmriStorage::default()), access.clone());
    let (items, items_router) = prepared_answer("/api/v0/equipment/items");
    let limits = Box::new(JmriStorage::default());
    let database = SharedDatabase::default();
    let ids = new_id_maker()?;
    let folders = DatabaseFolders {
        data_folder: data_folder.clone(),
        access: access.clone(),
    };
    let shared = database.clone();
    let inventory = Inventory::new(layout_settings, limits, folders, shared, items, ids);
    let inventory = Arc::new(inventory);
    start_refreshing(layout, Arc::clone(&inventory))?;
    let (backups, backups_router) = prepared_answer("/api/v0/layout/backup");
    let report = BackupReport::new(backups);
    let requests = request_address("/api/v0/requests", move |request| {
        answer_to(&inventory, request)
    });
    let mut pages = web_page::<Page>()
        .merge(items_router)
        .merge(backups_router)
        .merge(requests);

    let saver = running_mark
        .map(|mark| LayoutSaver::new(data_folder, access, mark, database, report)?.start())
        .transpose()?;

    if let Some(saver) = &saver {
        let button = back_up_now("/api/v0/layout/back_up_now", saver.back_up_now());
        pages = pages.merge(button);
    }

    let served = tokio::select! {
        served = serve(listener, settings.plain_http, pages) => served,
        asked = asked_to_quit() => asked,
    };

    if let Some(saver) = saver
        && let Err(problem) = finish_saving(saver).await
    {
        // `main` logs only the error that this function returns.
        if let Err(first_problem) = served {
            tracing::error!("{first_problem}");
        }

        return Err(problem.into());
    }

    Ok(served?)
}

// A person can still look at a layout if Dispatch-R may not write in its data
// folder. For example, a container can open the folder only for reading. This
// function then returns `None`, and Dispatch-R saves nothing.
//
// TODO: Show the messages of this function on the screen too. Put their words
// in the translation files. A person who opens Dispatch-R from an icon does not
// read the log.
fn claim_data_folder(folder: &Path) -> Result<Option<Arc<RunningMark>>, Box<dyn Error>> {
    if let Some(warning) = data_folder_warning(folder, DataFolderPlace::of(folder)) {
        tracing::warn!("{warning}");
    }

    let mark = match RunningMark::claim(folder) {
        Ok(mark) => Arc::new(mark),
        Err(error @ RunningMarkError::File(_)) => {
            tracing::warn!("{error}");
            return Ok(None);
        }
        Err(error) => return Err(error.into()),
    };

    mark.keep_checking()?;
    Ok(Some(mark))
}

// TODO: Listen on IPv6 too. Some networks have only IPv6 addresses.
fn listen(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
        .map_err(|error| format!("Dispatch-R cannot use port {port}: {error}"))
}

fn log_addresses(listener: &TcpListener, addresses: &[String]) -> io::Result<()> {
    // If the settings have port 0, the computer picks a free port.
    let port = listener.local_addr()?.port();

    for address in addresses {
        tracing::info!("open http://{address}:{port} in a browser");
    }

    Ok(())
}

// If `layout.toml` is missing, the server starts without the layout's settings.
fn read_layout_settings(file: &Path) -> io::Result<Option<LayoutSettings>> {
    match read_file(file, read_settings) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        settings => settings.map(Some),
    }
}

fn read_file<T, E: Display>(
    file: &Path,
    read_text: impl FnOnce(&str) -> Result<T, E>,
) -> io::Result<T> {
    let name = file.display();
    let text = fs::read_to_string(file).map_err(|error| {
        let problem = format!("Dispatch-R cannot read {name}: {error}");
        io::Error::new(error.kind(), problem)
    })?;
    read_text(&text)
        .map_err(|error| io::Error::other(format!("{name} has a mistake in it: {error}")))
}
