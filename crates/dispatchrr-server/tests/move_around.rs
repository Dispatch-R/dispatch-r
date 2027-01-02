//! A person moves between Home and the shop of a running server. The test draws
//! the whole page without a browser, and the page downloads from the server.
//! The car PHW 200 comes from the files of the sample layouts.

#[path = "common/browser.rs"]
mod browser;
#[path = "common/car_layout.rs"]
mod car_layout;
mod common;
#[path = "common/download.rs"]
mod download;
#[path = "common/frame_page.rs"]
mod frame_page;
#[path = "../../dispatchrr-web-shell/tests/common/mod.rs"]
mod page_settings;
#[path = "../../dispatchrr-inventory-screens/tests/screen/mod.rs"]
mod screen;
#[path = "common/server.rs"]
mod server;
#[path = "common/started.rs"]
mod started;

use car_layout::prepare;
use download::connect_to;
use frame_page::{Screen, open_page};
use screen::STILL_TO_LABEL;
use server::TestResult;
use started::start_and_list;

const HOME: &str = "<h1>Home</h1>";
const CAR: &str = "PHW 200";

// Returns where the link with this name goes.
fn address_of(page: &Screen, control: &str) -> TestResult<String> {
    let html = page.html();
    let name = format!(r#"data-control="{control}""#);
    let link = html.split('<').find(|tag| tag.contains(&name));
    let from_address = link.and_then(|tag| tag.split_once(r#"href=""#));
    let address = from_address.and_then(|(_, rest)| rest.split_once('"'));
    let (address, _) = address.ok_or_else(|| format!("no link {control}: {html}"))?;
    Ok(address.to_owned())
}

// Opens the address that the link has, as a browser does after a click.
fn follow(page: &mut Screen, control: &str) -> TestResult {
    let address = address_of(page, control)?;
    page.set_state(address);
    Ok(())
}

async fn wait_for_the_car(page: &mut Screen) {
    page.run_until(CAR, |page| page.html().contains(CAR)).await;
}

#[tokio::test]
async fn a_person_goes_from_home_to_the_cars_and_back() -> TestResult {
    let folder = tempfile::tempdir()?;
    prepare(folder.path())?;
    let (_server, port, _) = start_and_list(folder.path()).await?;
    connect_to(port);
    let mut page = open_page("#home");
    page.assert_shows(&[HOME], &[CAR]);

    // The shop's card on Home, then the Home tab.
    follow(&mut page, "card-shop")?;
    wait_for_the_car(&mut page).await;
    page.assert_shows(&[], &[HOME]);
    page.type_text("200");
    page.click(STILL_TO_LABEL);
    page.assert_shows(&["aria-pressed=true", CAR], &[]);
    follow(&mut page, "home")?;
    page.assert_shows(&[HOME], &[CAR]);

    // The shop's tab, then the Home tab. The person's search is still there.
    follow(&mut page, "job-shop")?;
    wait_for_the_car(&mut page).await;
    page.assert_shows(&[r#"value="200""#], &[]);

    // The link that skips to the screen goes to the part that has the cars.
    // Only a browser can move the keyboard focus there.
    let address = address_of(&page, "skip")?;
    let id = address
        .strip_prefix('#')
        .ok_or("the link leaves the page")?;
    let target = format!(r#"<main id="{id}" tabindex="-1">"#);
    let html = page.html();
    let (above, screen) = html.split_once(&target).ok_or("the link goes nowhere")?;
    let (screen, _) = screen
        .split_once("</main>")
        .ok_or("the screen has no end")?;
    assert!(above.contains(r#"data-control="skip""#), "{above}");
    assert!(screen.contains(CAR), "{screen}");

    follow(&mut page, "home")?;
    page.assert_shows(&[HOME], &[CAR]);

    // A person opens an old bookmark for a screen that does not exist.
    page.set_state("#no-such-screen".to_owned());
    page.assert_shows(&[], &[HOME, CAR]);
    follow(&mut page, "go-home")?;
    page.assert_shows(&[HOME], &[]);
    Ok(())
}
