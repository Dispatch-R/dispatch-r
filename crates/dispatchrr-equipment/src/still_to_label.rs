//! Finds out if a car or locomotive still needs a label code, and suggests the
//! next code. The rules are in
//! `docs/architecture/0003-label-codes-layouts-and-licenses.md` and in section
//! 1 of `docs/architecture/0005-inventory.md`.

use std::collections::{BTreeSet, HashSet};

use crate::{ItemEntry, ItemReading, LabelCodes, LayoutSettings, PlaceLookup, code_in_comment};

/// Label codes that the list of cars and locomotives may not have. Some of
/// these codes belong to cars that the layout's files no longer have.
#[derive(Debug, Default)]
pub struct SavedCodes {
    /// The newest saved code of each car.
    pub in_use: BTreeSet<String>,
    /// Codes that a newer code replaced or hides. They can still be on a
    /// printed label.
    pub earlier: BTreeSet<String>,
}

impl ItemReading {
    /// Returns true if the item's place uses label codes and the item has no
    /// label code yet.
    pub fn needs_label_code(&self) -> bool {
        self.label_codes != LabelCodes::Unused && self.label_code.is_none()
    }
}

impl LayoutSettings {
    /// Returns the next label code for the layout, such as `0043` if the
    /// highest is `0042`. Pass every item on the layout. If the layout has run
    /// out of codes, or `label_codes` is `Unused`, this returns `None`.
    pub fn next_label_code(
        &self,
        items: &[ItemEntry<'_>],
        places: &PlaceLookup<'_>,
        label_codes: LabelCodes,
        saved: &SavedCodes,
    ) -> Option<String> {
        let (LabelCodes::AfterRoadNumber(digits) | LabelCodes::InComment(digits)) = label_codes
        else {
            return None;
        };

        let readings = self.read_items(items, places).into_iter();
        let mut codes: Vec<_> = readings.filter_map(|item| item.label_code).collect();
        codes.extend(saved.in_use.iter().cloned());

        // Some cars have a code in the comment and a different code after the
        // road number. Count both codes.
        let after_number = LabelCodes::AfterRoadNumber(digits);

        if self.settings_in_use().contains(&after_number) {
            let items = items.iter();
            codes.extend(items.filter_map(|item| self.read_moved_code(item, after_number)?.1));
        }

        // Never suggest a code that is already written on a car or locomotive.
        let mut written: HashSet<_> = saved.earlier.iter().map(String::as_str).collect();

        for item in items {
            let (_, after_hyphen) = item.road_number.split_once('-').unwrap_or_default();
            written.extend(after_hyphen.split(|letter: char| !letter.is_ascii_digit()));
            written.extend(code_in_comment(item.comment, digits));
        }

        // A layout can have both three-digit and four-digit codes. To find the
        // next four-digit code, look only at the four-digit codes.
        let digits = usize::from(digits.get());
        codes.retain(|code| code.len() == digits);
        let highest = codes.iter().max().map_or("0", String::as_str);
        let later = (highest.parse::<u64>().ok()?..=u64::MAX).skip(1);
        let later = later.map(|next| format!("{next:0digits$}"));
        let mut later = later.take_while(|code| code.len() == digits);
        later.find(|code| !written.contains(code.as_str()))
    }
}
