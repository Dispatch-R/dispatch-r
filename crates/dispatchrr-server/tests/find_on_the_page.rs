//! A person uses the Find page of a running server. The tests draw the page
//! without a browser, and the page downloads from the server. The expected cars
//! and places come from the files of the sample layouts.

#[path = "common/browser.rs"]
mod browser;
#[path = "common/car_layout.rs"]
mod car_layout;
#[path = "common/cars.rs"]
mod cars;
mod common;
#[path = "common/download.rs"]
mod download;
#[path = "common/requests.rs"]
mod requests;
#[path = "../../dispatchrr-inventory-screens/tests/screen/mod.rs"]
mod screen;
#[path = "common/server.rs"]
mod server;
#[path = "common/started.rs"]
mod started;

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use car_layout::prepare;
use cars::car_id;
use common::copy_layout;
use dioxus::prelude::*;
use dispatchrr_inventory_screens::{FindPage, LayoutItems, TEXT_FILES};
use dispatchrr_web_shell::requests::RequestTimes;
use dispatchrr_web_shell::words::Words;
use download::{connect_to, download};
use requests::save;
use screen::{LAST_BUTTON, STILL_TO_LABEL};
use serde_json::json;
use server::{LONGEST_WAIT, TestResult, write_install_settings};
use started::start_and_list;
use tokio::net::TcpSocket;

// The server reads the layout again after this time.
const TIME_BETWEEN_READS: Duration = Duration::from_secs(10);

// The page waits this long before it asks the server again. In a test with this
// pause, the page asks again only if the person presses a button.
const NEVER: Duration = Duration::from_secs(3600);
const OFTEN: Duration = Duration::from_millis(100);

#[component]
fn Page(pause: Duration) -> Element {
    let files = [dispatchrr_equipment::TEXT_FILES, TEXT_FILES].concat();
    let words = Words::new(&files, &[])?;
    use_context_provider(|| words);
    use_context_provider(|| {
        let date_and_time = |_| Ok(("[a day]".to_owned(), "[a time]".to_owned()));
        let times = RequestTimes {
            pause,
            longest_answer: LONGEST_WAIT,
        };
        LayoutItems::new(download, date_and_time, times)
    });
    let is_open: Signal<bool> = use_context();

    rsx! {
        if is_open() {
            FindPage {}
        }
    }
}

// The value is true while the person has the Find page open.
type Screen = screen::Screen<bool>;

// Puts the sample layout in the data folder, without settings for the layout.
fn sample_folder(data_folder: &Path) -> TestResult {
    write_install_settings(data_folder)?;
    copy_layout("sample.jmri", &data_folder.join("layout"))?;
    Ok(())
}

fn open_page(pause: Duration) -> Screen {
    let page = VirtualDom::new_with_props(Page, PageProps { pause });
    let mut screen = Screen::draw(page, true);
    screen.longest_wait = LONGEST_WAIT;
    screen
}

impl Screen {
    async fn run_until_shown(&mut self, text: &str) {
        self.run_until(text, |screen| screen.html().contains(text))
            .await;
    }

    // Types in the search box, and waits for the row or for the message that
    // nothing matches.
    async fn search(&mut self, text: &str, row: &str) {
        self.type_text(text);
        let nothing = format!("Nothing matches “{text}”.");
        self.run_until(row, |screen| {
            screen.rows().iter().any(|number| number == row) || screen.html().contains(&nothing)
        })
        .await;
    }

    // Returns the road numbers of the rows, from top to bottom.
    fn rows(&self) -> Vec<String> {
        let html = self.html();
        let cells = html.split(r#"data-value="road-number">"#).skip(1);
        let numbers = cells.filter_map(|cell| cell.split('<').next());
        numbers.map(str::to_owned).collect()
    }
}

fn place(name: &str) -> String {
    format!(r#"data-value="place">{name}</td>"#)
}

#[tokio::test]
async fn a_person_finds_a_car_and_sees_where_it_is() -> TestResult {
    let folder = tempfile::tempdir()?;
    sample_folder(folder.path())?;
    let (_server, port, _) = start_and_list(folder.path()).await?;
    connect_to(port);
    let mut page = open_page(NEVER);
    page.run_until_shown("PHW 200").await;

    // The car file puts the car 12345-7 on the track `4s1`. The location file
    // calls that track Box A1, and it is part of the location Storage shelf.
    page.type_text("12345");
    page.run_until("one row", |page| page.rows() == ["PHW 12345-7"])
        .await;
    page.assert_shows(&[&place("Storage shelf › Box A1")], &[&place("Workbench")]);

    // The person leaves the page and comes back. The search is still there.
    page.set_state(false);
    page.set_state(true);
    page.run_until("one row", |page| page.rows() == ["PHW 12345-7"])
        .await;
    page.assert_shows(&[r#"value="12345""#], &[]);
    Ok(())
}

#[tokio::test]
async fn a_person_lists_the_cars_that_still_need_a_label() -> TestResult {
    let folder = tempfile::tempdir()?;
    prepare(folder.path())?;
    let (_server, port, list) = start_and_list(folder.path()).await?;
    let change = json!({
        "type": "equipment/change_item",
        "record": car_id(&list, "200")?,
        "was": { "label_code": "" },
        "now": { "label_code": list.next_code },
    });
    save(port, "3m2vhd6pcfs2e", &list, &change).await?;

    connect_to(port);
    let mut page = open_page(NEVER);
    page.run_until_shown("PHW 200").await;
    page.click(STILL_TO_LABEL);

    let rows = page.rows();
    assert!(!rows.contains(&"PHW 200".to_owned()), "{rows:?}");
    assert!(rows.contains(&"PHW 201".to_owned()), "{rows:?}");
    assert!(rows.contains(&"PHW 202".to_owned()), "{rows:?}");
    Ok(())
}

// Keeps the first 50 cars. The whole layout fills 900 pages, and a test would
// need half a minute to look at them all.
fn remove_most_cars(car_file: &Path) -> TestResult {
    let mut cars = 0;
    let text = fs::read_to_string(car_file)?;
    let lines = text.lines().filter(|line| {
        cars += usize::from(line.contains("<car "));
        !line.contains("<car ") || cars <= 50
    });
    let fewer_cars = lines.collect::<Vec<_>>().join("\n");
    fs::write(car_file, fewer_cars)?;
    Ok(())
}

// Returns the road name and number of every car and locomotive in the layout's
// files, sorted. A clone is a second record of an item, so it is not counted.
// See docs/reference/jmri-inventory-files.md.
fn items_in_files(layout: &Path) -> TestResult<Vec<String>> {
    let mut items = Vec::new();

    for (file, start) in [
        ("operations/OperationsCarRoster.xml", "<car "),
        ("operations/OperationsEngineRoster.xml", "<engine "),
    ] {
        let text = fs::read_to_string(layout.join("drive").join(file))?;
        let records = text.lines().map(str::trim_start);

        for record in records.filter(|line| line.starts_with(start)) {
            if record.contains(r#" clone="true""#) {
                continue;
            }

            let value = |name: &str| {
                let (_, rest) = record.split_once(&format!(r#" {name}=""#))?;
                rest.split_once('"').map(|(value, _)| value)
            };
            let road = value("roadName").ok_or("a record has no road name")?;
            let number = value("roadNumber").ok_or("a record has no road number")?;
            items.push(format!("{road} {number}").replace("&amp;", "&"));
        }
    }

    items.sort();
    Ok(items)
}

impl Screen {
    // Waits for the page with this number, and returns its road numbers.
    async fn page_of_the_list(&mut self, number: usize) -> Vec<String> {
        self.run_until_shown(&format!(">Page {number}</span>"))
            .await;
        let rows = self.rows().into_iter();
        rows.map(|row| row.replace("&#38;", "&")).collect()
    }
}

#[tokio::test]
async fn a_person_looks_through_the_whole_list() -> TestResult {
    let folder = tempfile::tempdir()?;
    write_install_settings(folder.path())?;
    let layout = folder.path().join("layout");
    // Every locomotive in this layout's roster is also in its locomotive file.
    copy_layout("mega.jmri", &layout)?;
    remove_most_cars(&layout.join("drive/operations/OperationsCarRoster.xml"))?;
    let expected = items_in_files(&layout)?;
    // A page has 20 rows.
    let last_page = expected.len().div_ceil(20);
    assert!(last_page > 2, "{last_page}");
    let (_server, port, _) = start_and_list(folder.path()).await?;
    connect_to(port);
    let mut page = open_page(NEVER);
    let mut shown = page.page_of_the_list(1).await;
    page.assert_shows(&[], &[r#"data-control="previous-page""#]);
    let mut before_last = Vec::new();

    for number in 2..=last_page {
        page.click("next-page");
        let rows = page.page_of_the_list(number).await;
        assert!(!rows.is_empty() && rows.len() <= 20, "{number}: {rows:?}");

        if number == last_page - 1 {
            before_last.clone_from(&rows);
        }

        shown.extend(rows);
    }

    page.assert_shows(&[], &[r#"data-control="next-page""#]);
    shown.sort();
    let difference = shown.iter().zip(&expected).find(|(row, item)| row != item);
    assert_eq!(difference, None);
    assert_eq!(shown.len(), expected.len());

    page.click("previous-page");
    assert_eq!(page.page_of_the_list(last_page - 1).await, before_last);
    Ok(())
}

#[tokio::test]
async fn a_person_tries_again_after_the_server_was_off() -> TestResult {
    // The system refuses a connection to a port if nobody listens on it. This
    // socket keeps the port while the server is off.
    let off = TcpSocket::new_v4()?;
    off.bind("127.0.0.1:0".parse()?)?;
    connect_to(off.local_addr()?.port());
    let mut page = open_page(NEVER);
    page.run_until_shown("Can't get your list.").await;
    page.assert_shows(
        &["Check that this device is online", "Try again"],
        &[r#"id="find""#],
    );

    let folder = tempfile::tempdir()?;
    sample_folder(folder.path())?;
    let (_server, port, _) = start_and_list(folder.path()).await?;
    connect_to(port);
    // The page drew this button after its other buttons.
    page.click(LAST_BUTTON);
    page.run_until_shown("PHW 200").await;
    page.assert_shows(&[r#"id="find""#], &["Can't get your list."]);
    Ok(())
}

#[tokio::test]
async fn a_change_in_the_home_program_shows_on_the_page() -> TestResult {
    let folder = tempfile::tempdir()?;
    sample_folder(folder.path())?;
    let (_server, port, _) = start_and_list(folder.path()).await?;
    connect_to(port);
    let mut page = open_page(OFTEN);
    page.run_until_shown("PHW 201").await;

    // A person gives the car 201 the number 301 in the home program.
    let cars = folder
        .path()
        .join("layout/drive/operations/OperationsCarRoster.xml");
    let old_file = fs::read_to_string(&cars)?;
    let new_file = old_file
        .replace("PHW201", "PHW301")
        .replace("\"201\"", "\"301\"");
    assert_ne!(old_file, new_file);
    fs::write(&cars, new_file)?;

    let start = Instant::now();

    loop {
        page.search("201", "PHW 201").await;
        page.search("301", "PHW 301").await;

        if page.rows() == ["PHW 301"] {
            break;
        }

        let waited = start.elapsed();
        assert!(
            waited < TIME_BETWEEN_READS + LONGEST_WAIT,
            "{}",
            page.html()
        );
    }

    page.search("201", "PHW 201").await;
    page.assert_shows(&["Nothing matches “201”."], &[]);
    Ok(())
}
