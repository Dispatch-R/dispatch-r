//! Checks the form that gives a car a label. These tests run without a browser.
//! A pretend server in this file answers the form.

use std::cell::RefCell;
use std::num::NonZeroU8;

use dioxus::prelude::*;
use dispatchrr_core::{PermanentId, TextFile};
use dispatchrr_equipment::RecordKeys;
use dispatchrr_equipment::{CarChange, ChangeProblem, InventoryItem, ItemKeys};
use dispatchrr_inventory::ItemSearch;
use dispatchrr_inventory_screens::{CarToLabel, ChangeTask, Find, LabelMaker, TEXT_FILES};
use dispatchrr_web_shell::words::{self, Words};
use gibberish::untranslated_text;
use made_up_items::boxcar;
use screen::{LAST_BUTTON, STILL_TO_LABEL, form_data};
use serde_json::{Value, json};

#[path = "../../dispatchrr-web-shell/tests/common/gibberish.rs"]
mod gibberish;
mod made_up_items;
mod screen;

const FORM: &str = r#"class="label-form""#;
const SAVED: &str = r#"class="saved-label""#;
const FIELD: &str = "label-code";
const FIRST_ROW: &str = "item-0";

type Answer = Result<(), Option<ChangeProblem>>;

#[derive(Default)]
struct Server {
    answers: Vec<Answer>,
    changes: Vec<CarChange>,
    next_code: Option<String>,
    has_no_ids: bool,
}

thread_local! {
    static SERVER: RefCell<Server> = RefCell::default();
}

fn server<T>(use_server: impl FnOnce(&mut Server) -> T) -> T {
    SERVER.with_borrow_mut(use_server)
}

const ID: &str = "2222222222223";

fn id() -> Option<PermanentId> {
    ID.parse().ok()
}

#[component]
fn Page(files: Vec<TextFile>) -> Element {
    let words = Words::new(&files, &[])?;
    use_context_provider(|| words);
    let mut list: Signal<ItemSearch> = use_context();
    let labels = LabelMaker {
        look_up: use_callback(|_| {
            server(|server| {
                Some(CarToLabel {
                    id: id().filter(|_| !server.has_no_ids)?,
                    next_code: server.next_code.clone(),
                })
            })
        }),
        save: use_callback(move |change: CarChange| -> ChangeTask {
            Box::pin(async move {
                let answer = server(|server| {
                    server.changes.push(change.clone());
                    server.answers.remove(0)
                });
                answer?;

                // The next list from the server has the new label.
                if let CarChange::Change { now, .. } = change {
                    let mut car = unlabeled();
                    car.label_code = now
                        .get("label_code")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    car.needs_label_code = false;
                    list.set(ItemSearch::new(vec![car], &[]));
                }

                Ok(())
            })
        }),
    };

    rsx! { Find { list, typed: use_signal(String::new), notice: Vec::new(), labels } }
}

type Screen = screen::Screen<ItemSearch>;

fn open(items: Vec<InventoryItem>, answers: Vec<Answer>) -> Screen {
    let files = [words::TEXT_FILES, TEXT_FILES].concat();
    open_with(files, items, answers)
}

fn open_with(files: Vec<TextFile>, items: Vec<InventoryItem>, answers: Vec<Answer>) -> Screen {
    server(|server| {
        *server = Server {
            answers,
            next_code: Some("0048".to_owned()),
            ..Server::default()
        };
    });
    let page = VirtualDom::new_with_props(Page, PageProps { files });
    Screen::draw(page, ItemSearch::new(items, &[]))
}

fn unlabeled() -> InventoryItem {
    let mut car = boxcar();
    car.road_number.code = None;
    "12345".clone_into(&mut car.details.common.full_road_number);
    car.label_code = None;
    car.needs_label_code = true;
    car
}

async fn save(screen: &mut Screen) {
    let count = server(|server| server.changes.len());
    screen.send("form", "submit", form_data(""));
    screen
        .run_until("the save", |screen| {
            let is_sent = server(|server| server.changes.len() > count);
            is_sent && !screen.html().contains("Saving…")
        })
        .await;
}

fn sent(was: &str, now: &str) -> Value {
    json!({
        "type": "equipment/change_item",
        "record": ID,
        "was": { "label_code": was },
        "now": { "label_code": now },
    })
}

fn changes() -> Vec<Value> {
    let changes = server(|server| server.changes.clone());
    changes.iter().map(|change| json!(change)).collect()
}

#[tokio::test]
async fn a_car_gets_the_next_free_label() {
    let mut screen = open(vec![unlabeled()], vec![Ok(())]);
    screen.assert_shows(&["Give it a label", "No label"], &[FORM]);

    screen.click(FIRST_ROW);
    screen.assert_shows(&[FORM, r#"value="0048""#, "ATSF 12345"], &[SAVED]);

    save(&mut screen).await;
    assert_eq!(changes(), [sent("", "0048")]);
    let label = r#"<span class="label-code" translate="no">0048</span>"#;
    let row_label = r#"data-value="box-code">0048<"#;
    screen.assert_shows(
        &[
            SAVED,
            "ATSF 12345 now has label 0048.",
            "Write on the label:",
            label,
            row_label,
        ],
        &[FORM, "No label"],
    );
}

#[tokio::test]
async fn a_labeled_car_leaves_the_still_to_label_list() {
    let mut screen = open(vec![unlabeled()], vec![Ok(())]);
    screen.click(STILL_TO_LABEL);
    screen.click(FIRST_ROW);
    save(&mut screen).await;
    screen.assert_shows(
        &["Nothing is left to label.", "now has label 0048"],
        &[FIRST_ROW],
    );
}

#[tokio::test]
async fn a_person_can_change_a_label_and_leave_out_the_zeros() {
    let mut screen = open(vec![boxcar()], vec![Ok(())]);
    screen.assert_shows(&["Change label"], &["Give it a label"]);
    screen.click(FIRST_ROW);
    screen.type_in(FIELD, " 77 ");
    save(&mut screen).await;
    assert_eq!(changes(), [sent("0042", "0077")]);
}

#[tokio::test]
async fn cancel_closes_the_form_and_saves_nothing() {
    let mut screen = open(vec![unlabeled()], Vec::new());
    screen.click(FIRST_ROW);
    screen.click(LAST_BUTTON);
    screen.assert_shows(&["No label"], &[FORM, SAVED]);
    assert_eq!(changes(), Vec::<Value>::new());
}

#[tokio::test]
async fn the_form_does_not_send_an_empty_label() {
    let mut screen = open(vec![unlabeled()], Vec::new());
    screen.click(FIRST_ROW);

    screen.type_in(FIELD, " ");
    screen.send("form", "submit", form_data(""));
    screen
        .run_until("the reason", |screen| {
            screen.html().contains("Fill in the label.")
        })
        .await;
    assert_eq!(changes(), Vec::<Value>::new());
}

#[tokio::test]
async fn the_form_shows_why_a_label_was_refused() {
    let digits = NonZeroU8::new(4).unwrap();
    let fields = vec!["road_number".to_owned()];
    let cases = [
        (
            "42",
            ChangeProblem::CodeInUse {
                item: id().unwrap(),
            },
            "Label 0042 is already in use.",
        ),
        (
            "48a",
            ChangeProblem::BadLabelCode { digits },
            "A label is 4 digits.",
        ),
        (
            "50",
            ChangeProblem::RefusedValues { fields },
            "This label does not fit",
        ),
        ("50", ChangeProblem::NoSuchItem, "This label was not saved."),
    ];

    for (typed, problem, reason) in cases {
        let mut screen = open(vec![unlabeled()], vec![Err(Some(problem))]);
        screen.click(FIRST_ROW);
        screen.type_in(FIELD, typed);
        save(&mut screen).await;
        screen.assert_shows(&[FORM, reason], &[SAVED]);
    }
}

#[tokio::test]
async fn a_lost_connection_keeps_the_form_open() {
    let mut screen = open(vec![unlabeled()], vec![Err(None), Ok(())]);
    screen.click(FIRST_ROW);
    save(&mut screen).await;
    screen.assert_shows(&[FORM, "Your changes were not saved. Try again."], &[SAVED]);
    save(&mut screen).await;
    screen.assert_shows(&[SAVED], &[FORM]);
}

#[tokio::test]
async fn if_no_label_is_free_the_field_starts_empty() {
    let mut screen = open(vec![unlabeled()], Vec::new());
    server(|server| server.next_code = None);
    screen.click(FIRST_ROW);
    screen.assert_shows(&[FORM, r#"value="""#], &["0048"]);
}

#[test]
fn a_person_can_click_only_a_car_that_uses_labels() {
    let mut engine = unlabeled();
    engine.keys = ItemKeys::Locomotive(RecordKeys::Equipment("engine".to_owned()));
    let mut on_layout = unlabeled();
    on_layout.needs_label_code = false;
    open(vec![engine, on_layout, unlabeled()], Vec::new())
        .assert_shows(&["item-2"], &["item-0", "item-1"]);
}

#[tokio::test]
async fn a_person_cannot_click_a_car_without_an_id_or_a_gray_row() {
    let mut screen = open(vec![unlabeled()], Vec::new());
    screen.type_text("ATSF");
    screen.assert_shows(&["data-stale=true"], &[FIRST_ROW]);
    server(|server| server.has_no_ids = true);
    screen
        .run_until("the search", |screen| {
            screen.html().contains("data-stale=false")
        })
        .await;
    screen.assert_shows(&["ATSF 12345"], &[FIRST_ROW]);
}

// This test draws the form with every translation missing. The page then shows
// gibberish in square brackets. The made-up names here have square brackets
// too.
#[tokio::test]
async fn every_word_of_the_form_comes_from_a_text_file() {
    let files = [words::TEXT_FILES[1], TEXT_FILES[1]];
    let files = files.map(|file| TextFile {
        language: "tlh",
        ..file
    });
    let mut car = unlabeled();
    "[ATSF]".clone_into(&mut car.details.common.road_name);
    "[Boxcar]".clone_into(&mut car.details.type_name);
    car.place = None;
    let mut screen = open_with(files.to_vec(), vec![car], vec![Err(None), Ok(())]);
    screen.click(FIRST_ROW);
    save(&mut screen).await;
    screen.assert_shows(&[FORM, "form-problems"], &[]);
    assert_eq!(untranslated_text(&screen.html()), [""; 0]);
    save(&mut screen).await;
    screen.assert_shows(&[SAVED], &[]);
}

#[tokio::test]
async fn a_new_list_does_not_close_the_form() {
    let mut screen = open(vec![unlabeled()], Vec::new());
    screen.click(FIRST_ROW);
    screen.type_in(FIELD, "0077");
    screen.set_state(ItemSearch::new(vec![boxcar()], &[]));
    screen.assert_shows(&[FORM, r#"value="0077""#], &[]);
}
