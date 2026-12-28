//! Draws the settings panel. A person opens the panel to change a setting.

use dioxus::prelude::*;
use dispatchrr_core::MessageError;

use crate::icons::PERSON_ICON;
use crate::looks::{Look, choose_look};
use crate::popup::{Popup, close_on_escape, close_others, popup_button};
use crate::words::message;

pub(crate) const THEME_SETTING: &str = "theme";

/// The settings that a person can choose for the page.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// Every look that the page offers.
    pub looks: &'static [Look],
    /// The name of the look that the page uses now.
    pub look: Signal<&'static str>,
    /// The theme that the person chose.
    pub theme: Signal<Theme>,
    /// Saves a choice for the person's next visit. The first argument is the
    /// name of the setting. The second argument is the name of the choice.
    pub save: fn(&str, &str),
}

/// A theme is a set of colors for the page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Theme {
    /// Uses the colors that the person's device asks for.
    #[default]
    Auto,
    /// Dark words on a light page.
    Light,
    /// Light words on a dark page.
    Dark,
    /// Words and borders that stand out strongly from the page.
    HighContrast,
}

impl Theme {
    const ALL: [Self; 4] = [Self::Auto, Self::Light, Self::Dark, Self::HighContrast];

    /// Returns the name that the browser saves for this theme.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::HighContrast => "contrast",
        }
    }

    /// Finds the theme that has this name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.name() == name)
    }

    /// Returns `more` if the page should have high contrast. Otherwise, returns
    /// `standard`. `asked` is true if the person's device asks for high
    /// contrast.
    pub fn contrast(self, asked: bool) -> &'static str {
        let high = self == Self::HighContrast || (self == Self::Auto && asked);
        if high { "more" } else { "standard" }
    }
}

pub(crate) fn draw_settings(settings: Settings, open: Signal<Option<Popup>>) -> Element {
    let label = message("web-shell-your-settings")?;
    let button = popup_button(Popup::Settings, "top-button", PERSON_ICON, &label, open)?;
    let looks = choose_look(settings)?;
    let themes = choose_theme(settings)?;

    rsx! {
        div {
            class: "settings",
            // The panel closes when a person clicks the page or moves the
            // keyboard focus there. The next lines keep the panel open while a
            // person uses the settings inside it.
            onclick: |click| click.stop_propagation(),
            onfocusin: move |focus| {
                focus.stop_propagation();
                close_others(Popup::Settings, open);
            },
            onkeydown: move |press| close_on_escape(&press.key(), open),
            {button}
            if open() == Some(Popup::Settings) {
                div {
                    id: Popup::Settings.id(),
                    class: "settings-panel",
                    role: "group",
                    aria_label: "{label}",
                    tabindex: "-1",
                    {looks}
                    {themes}
                }
            }
        }
    }
}

fn choose_theme(settings: Settings) -> Element {
    let choices = Theme::ALL.into_iter().map(|theme| {
        Ok(Choice {
            value: theme,
            name: theme.name(),
            label: theme_label(theme)?,
        })
    });
    let choices = choices.collect::<Result<Vec<_>, MessageError>>()?;
    let heading = message("web-shell-theme")?;
    draw_choices(
        THEME_SETTING,
        &heading,
        choices,
        settings.theme,
        settings.save,
    )
}

fn theme_label(theme: Theme) -> Result<String, MessageError> {
    match theme {
        Theme::Auto => message("web-shell-theme-auto"),
        Theme::Light => message("web-shell-theme-light"),
        Theme::Dark => message("web-shell-theme-dark"),
        Theme::HighContrast => message("web-shell-theme-contrast"),
    }
}

/// One of the values that a person can pick for a setting.
pub(crate) struct Choice<T> {
    pub(crate) value: T,
    /// The name that the browser saves for this value.
    pub(crate) name: &'static str,
    pub(crate) label: String,
}

/// Draws a list of choices. A person can pick one of them.
pub(crate) fn draw_choices<T: Copy + PartialEq + 'static>(
    setting: &'static str,
    heading: &str,
    choices: Vec<Choice<T>>,
    mut chosen: Signal<T>,
    save: fn(&str, &str),
) -> Element {
    rsx! {
        fieldset {
            legend { class: "job-group", {heading} }
            for Choice { value , name , label } in choices {
                label { key: "{name}", class: "choice",
                    input {
                        r#type: "radio",
                        name: "{setting}",
                        value: name,
                        checked: chosen() == value,
                        "data-control": "{setting}-{name}",
                        "data-setting": "{saved_as(setting)}={name}",
                        onchange: move |_| {
                            chosen.set(value);
                            save(setting, name);
                        },
                    }
                    {label}
                }
            }
        }
    }
}

/// Returns the key for a saved setting in the browser's storage.
pub(crate) fn saved_as(setting: &str) -> String {
    format!("dr-{setting}")
}
