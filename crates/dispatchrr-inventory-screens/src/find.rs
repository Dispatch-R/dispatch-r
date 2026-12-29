//! Draws the Find screen. A person can search for a road name, a road number,
//! or the code on a label. The screen then lists the cars and locomotives that
//! match.

use std::time::Duration;

use dioxus::core::{Task, queue_effect};
use dioxus::prelude::*;
use dispatchrr_core::{FluentArgs, MessageError};
use dispatchrr_equipment::InventoryItem;
use dispatchrr_inventory::{ITEMS_PER_PAGE, InventorySearch, ItemSearch};
use dispatchrr_web_shell::browser::show_from_top;
use dispatchrr_web_shell::words::{message, message_with};
use futures_timer::Delay;

use crate::equipment_list::{EquipmentList, PickedCar, row_button};
use crate::label_form::{CarToLabel, LabelForm, LabelMaker, SavedLabel};
use crate::page_buttons::PageButtons;
use crate::search_form::SearchForm;

// Holds what the screen shows after a search.
#[derive(Debug, Clone, PartialEq)]
struct Results {
    search: InventorySearch,
    items: Vec<InventoryItem>,
    total: usize,
    still_to_label: usize,
    layout_is_empty: bool,
}

impl Results {
    fn new(list: &ItemSearch, search: InventorySearch) -> Self {
        let found = list.find(&search.text, search.still_to_label, search.page);
        Self {
            items: found.items.into_iter().cloned().collect(),
            total: found.total,
            still_to_label: list.still_to_label(),
            layout_is_empty: list.is_empty(),
            // If the list has fewer pages than the person asked for, this is
            // the last page.
            search: InventorySearch {
                page: found.page,
                ..search
            },
        }
    }
}

// The screen shows one of these above the list.
#[derive(Debug, Clone, PartialEq)]
enum LabelStep {
    Typing(PickedCar, CarToLabel),
    Saved(InventoryItem),
}

// The list changes when a person stops typing for this long. If the list
// changed after every letter, the rows would flicker while the person types.
//
// TODO: If version 0.8 of the crate dioxus-sdk-time
// (https://crates.io/crates/dioxus-sdk-time) is out, use its function
// `use_debounce` for this pause. Version 0.7.0 turns on the default features of
// Dioxus (https://dioxuslabs.com/), and the web page leaves those features out.
const TYPING_PAUSE: Duration = Duration::from_millis(250);

/// Draws the Find screen, which searches `list`. If the caller replaces the
/// list, the new rows show after the next search. The caller shows `notice`
/// above the screen. If `notice` changes, the new rows show at once. If the
/// caller passes `labels`, a person can give a car a label code.
///
/// TODO: If the server cannot open a folder of the layout, it can still send an
/// old list. Show a message above that list.
///
/// TODO: If the search box is empty, show the person's recent items above the
/// list. Show the items that belong to the person there too. See UI-38 in
/// docs/requirements/screens.md.
///
/// TODO: Give the shop a tab that shows each place and the items in it. People
/// can then browse the places there, and the Find screen does not need to group
/// its rows by place. If the search box is empty, the rows show every item.
#[component]
pub fn Find(
    list: ReadSignal<ItemSearch>,
    typed: Signal<String>,
    notice: ReadSignal<Vec<String>>,
    labels: Option<LabelMaker>,
) -> Element {
    // The caller keeps the text of the search box.
    let mut typed = typed;
    // While this holds a task, the person may still be typing. The rows on the
    // screen are then from an earlier search.
    let mut typing = use_signal(|| None::<Task>);
    // If rows moved by themselves, a person could press the wrong one. The
    // screen keeps the results of the last search, and `peek` does not draw the
    // screen again when a newer list arrives.
    let mut results = use_signal(|| {
        let search = InventorySearch {
            text: typed.peek().clone(),
            ..InventorySearch::default()
        };
        Results::new(&list.peek(), search)
    });

    let mut label_step = use_signal(|| None::<LabelStep>);

    use_effect(move || {
        let list = list.read();
        let shown = results.peek().clone();

        // An empty list has no rows that could move. The person sees the new
        // list at once.
        if shown.layout_is_empty {
            results.set(Results::new(&list, shown.search));
        }
    });
    use_effect(move || {
        // If the message above the rows changes, it can move the rows anyway.
        // It can also give the time of the newest list.
        notice.read();
        let search = results.peek().search.clone();
        results.set(Results::new(&list.peek(), search));
    });

    // This line can return early. Dioxus needs the same signals and effects
    // each time it draws the screen, so they are above this line.
    let title = message("inventory-find-title")?;

    let mut search_now = move |still_to_label, page| {
        if let Some(earlier) = typing.take() {
            earlier.cancel();
        }

        let search = InventorySearch {
            text: typed(),
            still_to_label,
            page,
        };
        results.set(Results::new(&list.peek(), search));
    };
    let search_after_typing = move |text| {
        typed.set(text);
        let search = spawn(async move {
            Delay::new(TYPING_PAUSE).await;
            let still_to_label = results.peek().search.still_to_label;
            search_now(still_to_label, 1);
        });

        if let Some(earlier) = typing.replace(Some(search)) {
            earlier.cancel();
        }
    };
    let open_page = move |page| {
        // The person picks `page` from the list on the screen. If they have
        // typed something new since then, the new search shows its page 1.
        let shown = results.peek().search.clone();
        let page = if typed() == shown.text { page } else { 1 };
        search_now(shown.still_to_label, page);

        // The page buttons are below the list. The screen scrolls up, so that
        // the person sees the first row of the new page.
        show_from_top(".equipment-list");
    };
    let pick = move |picked: PickedCar| {
        // Another device can use up a label code at any time. This line gets the
        // code that is free now.
        let Some(car) = labels.and_then(|labels| labels.find(&picked.item)) else {
            return;
        };

        label_step.set(Some(LabelStep::Typing(picked, car)));
        queue_effect(|| show_from_top(".label-form"));
    };
    let show_saved = move |item| {
        label_step.set(Some(LabelStep::Saved(item)));
        // The saved car can now be missing from the Still to label list.
        let search = results.peek().search.clone();
        results.set(Results::new(&list.peek(), search));
        queue_effect(|| show_from_top(".saved-label"));
    };
    let mut cancel = move |row| {
        label_step.set(None);
        queue_effect(move || show_from_top(&row_button(row)));
    };
    let (picked, saved) = match label_step() {
        Some(LabelStep::Typing(picked, car)) => (Some((picked, car)), None),
        Some(LabelStep::Saved(item)) => (None, Some(item)),
        None => (None, None),
    };
    let results = results();

    rsx! {
        document::Title { {title} }
        SearchForm {
            text: typed(),
            only_unlabeled: results.search.still_to_label,
            still_to_label: results.still_to_label,
            on_type: search_after_typing,
            on_switch: move |still_to_label| search_now(still_to_label, 1),
        }
        if let Some(((PickedCar { row, item }, car), labels)) = picked.zip(labels) {
            LabelForm {
                // Another car gets a new form.
                key: "{car.id}",
                item,
                car,
                labels,
                on_saved: show_saved,
                on_cancel: move |()| cancel(row),
            }
        }
        div { class: "label-status", role: "status", "data-announce": "",
            if let Some(item) = saved {
                SavedLabel { item }
            }
        }
        ResultList {
            results,
            is_old: typing.read().is_some(),
            labels,
            on_page: open_page,
            on_pick: pick,
        }
    }
}

// `is_old` is true while the person types a new search. The rows are gray
// during that time, and nobody can click them.
#[component]
fn ResultList(
    results: Results,
    is_old: bool,
    labels: Option<LabelMaker>,
    on_page: EventHandler<usize>,
    on_pick: EventHandler<PickedCar>,
) -> Element {
    let status = describe(&results)?;
    let Results {
        search,
        items,
        total,
        ..
    } = results;
    let has_filter = !search.text.trim().is_empty() || search.still_to_label;

    // If a search has more matches than fit on one page, the screen shows the
    // number of matches. If the number changes, a screen reader announces it.
    let status_class = match total {
        0 => "nothing-found",
        _ if has_filter && total > ITEMS_PER_PAGE => "matches",
        _ => "hidden-text",
    };

    rsx! {
        p { role: "status", class: status_class, "data-announce": "", {status} }

        if total > 0 {
            div { class: "list-page",
                div { class: "results", "data-stale": is_old, aria_busy: is_old,
                    EquipmentList { items, labels: labels.filter(|_| !is_old), on_pick }
                }
                PageButtons { page: search.page, total, on_page }
            }
        }
    }
}

fn describe(results: &Results) -> Result<String, MessageError> {
    let text = results.search.text.trim();
    let mut args = FluentArgs::new();
    args.set("count", results.total);
    args.set("text", text);

    match (results.total, results.search.still_to_label) {
        (1.., _) => message_with("inventory-matches", &args),
        (0, true) if text.is_empty() => message("inventory-nothing-to-label"),
        (0, true) => message_with("inventory-nothing-to-label-matches", &args),
        (0, false) if text.is_empty() => message("inventory-no-items"),
        (0, false) => message_with("inventory-nothing-matches", &args),
    }
}
