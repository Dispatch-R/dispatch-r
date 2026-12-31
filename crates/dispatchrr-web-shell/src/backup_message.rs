//! Shows a line of text if Dispatch-R cannot copy the layout's changes into the
//! layout's folder. The screen calls such a copy a backup.
//!
//! After the second failed try, the top bar shows a short line of text. When a
//! backup works again, the line goes away.
//!
//! TODO: The page has no sign-in yet. Once people can sign in, show the line
//! only to people who may change the layout.
//!
//! TODO: On a page with train controls, show the line only if the top bar has
//! room for it. Otherwise the line pushes the controls down under a person's
//! finger.

use dioxus::core::anyhow;
use dioxus::prelude::*;
use dispatchrr_core::FluentArgs;
use dispatchrr_core::backup::{BackupFailure, BackupState};
use futures_timer::Delay;

use crate::browser::{Download, warn};
use crate::requests::{RequestTimes, within};
use crate::words::{TimeOrDay, message, message_with};

const STATE_ADDRESS: &str = "/api/v0/layout/backup";

// The HTTP status of an answer that has the state.
const OK: u16 = 200;

// A network drive that is only waking up can make one try fail. The next try
// follows one minute later, or five minutes later if the layout is closed.
const FAILED_TRIES_BEFORE_A_MESSAGE: u32 = 2;

/// Holds the last answer about the backups. If the page's root component shares
/// these values as a [Dioxus](https://dioxuslabs.com/) context, the frame shows
/// a line about failed backups.
#[derive(Debug, Clone, Copy)]
pub struct Backups {
    download: Download,
    time_or_day: TimeOrDay,
    times: RequestTimes,
    // The value is `None` until there is something to tell a person.
    failure: Signal<Option<BackupFailure>>,
    has_wide_bar: Signal<bool>,
    // A screen reader reads this text aloud when the text changes.
    spoken: Signal<String>,
}

impl Backups {
    /// Starts with no message. The page then asks the server through
    /// `download`.
    pub fn new(download: Download, time_or_day: TimeOrDay, times: RequestTimes) -> Self {
        Self {
            download,
            time_or_day,
            times,
            failure: Signal::new(None),
            has_wide_bar: Signal::new(false),
            spoken: Signal::new(String::new()),
        }
    }

    /// Sets whether the top bar has room for the line. If it has no room, the
    /// line is below the bar and scrolls away with the page.
    pub fn set_has_wide_bar(mut self, has_wide_bar: bool) {
        self.has_wide_bar.set(has_wide_bar);
    }

    // Asks the server about the backups once. If no answer arrives, the screen
    // stays as it is.
    async fn ask(self) {
        let answer = within(self.times.longest_answer, self.read_state()).await;

        if let Err(problem) = answer.and_then(|state| self.show(state)) {
            warn(&problem);
        }
    }

    async fn read_state(self) -> Result<BackupState> {
        let answer = (self.download)(STATE_ADDRESS).await?;

        if answer.status != OK {
            return Err(anyhow!("the server answered with status {}", answer.status).into());
        }

        Ok(serde_json::from_str(&answer.text.await?)?)
    }

    fn show(mut self, state: BackupState) -> Result<()> {
        // Right after a start, the server has not tried a backup yet. A line
        // that is already there stays.
        if !state.was_tried {
            self.say(String::new());
            return Ok(());
        }

        let has_line = self.failure.peek().is_some();

        // Once the line is there, it stays until a backup works. If the server
        // starts again, it counts the failed tries from the start.
        let failure = state
            .failure
            .filter(|failure| has_line || failure.failed_tries >= FAILED_TRIES_BEFORE_A_MESSAGE);

        let spoken = match &failure {
            Some(failure) if !has_line => Some(self.line_text(failure)?),
            None if has_line => Some(message("web-shell-backup-works")?),
            _ => None,
        };

        // A screen reader reads a text aloud once. The page then removes the
        // text, because it can become false.
        self.say(spoken.unwrap_or_default());

        // The page draws the line again after each answer. If the day has ended
        // since the last answer, the line now shows the date of the last
        // backup.
        self.failure.set(failure);
        Ok(())
    }

    fn say(mut self, text: String) {
        if *self.spoken.peek() != text {
            self.spoken.set(text);
        }
    }

    fn line_text(self, failure: &BackupFailure) -> Result<String> {
        let Some(time) = failure.last_backup else {
            return Ok(message("web-shell-backup-none")?);
        };

        let mut args = FluentArgs::new();
        args.set("time", (self.time_or_day)(time)?);
        Ok(message_with("web-shell-backup-since", &args)?)
    }
}

/// Draws the line about failed backups. The frame has one of these components
/// in the top bar and one below it. Only one of them shows the line. If the
/// page shares no [`Backups`], this component draws nothing.
#[component]
pub(crate) fn BackupLine(in_top_bar: bool) -> Element {
    let Some(backups) = try_use_context::<Backups>() else {
        return rsx! {};
    };

    let failure = backups.failure.read();
    let failure = failure.as_ref();

    let Some(failure) = failure.filter(|_| (backups.has_wide_bar)() == in_top_bar) else {
        return rsx! {};
    };

    let line = backups.line_text(failure)?;

    rsx! {
        div { class: "backup-line", "data-component": "backup-line",
            p { {line} }
        }
    }
}

/// Asks the server about the backups while the page is open. Screen readers
/// announce the news. If the page shares no [`Backups`], this component does
/// nothing.
#[component]
pub(crate) fn BackupSpeech() -> Element {
    let backups = try_use_context::<Backups>();
    use_future(move || async move {
        let Some(backups) = backups else {
            return;
        };

        loop {
            backups.ask().await;
            Delay::new(backups.times.pause).await;
        }
    });
    let text = backups.map(|backups| (backups.spoken)());

    rsx! {
        if let Some(text) = text {
            p { role: "status", class: "hidden-text", "data-announce": "", {text} }
        }
    }
}
