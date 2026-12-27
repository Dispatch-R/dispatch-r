//! Lists the reporting marks and names of real railroads. For example, "ATSF"
//! and "Santa Fe" are the same railroad. The crate can also compare two names.
//! The list comes from [Wikidata](https://www.wikidata.org/).

use std::collections::HashMap;
use std::sync::LazyLock;

const FILE: &str = include_str!("../names.txt");

// Describes a name that belongs to only one railroad on the list.
struct ListedName {
    // The first railroad on the list has the number 0.
    railroad: usize,
    is_mark: bool,
}

// Holds every name on the list, with "and" for each "&". The value is `None` if
// several railroads have the name.
static NAMES: LazyLock<HashMap<String, Option<ListedName>>> = LazyLock::new(names_by_text);

/// Returns one group of names for each railroad. The reporting marks come
/// first, as in `["PRR", "Pennsylvania Railroad", "Pennsy"]`.
pub fn groups() -> impl Iterator<Item = Vec<String>> {
    lines().map(|line| with_both_forms(line.split(" | ")))
}

/// Returns the reporting marks of each railroad, such as `["CP", "CPAA"]`. A
/// mark that has a small letter is not included.
pub fn reporting_marks() -> impl Iterator<Item = Vec<&'static str>> {
    // Each line of names.txt starts with the reporting marks of one railroad.
    // The marks stop before the first name that has a space or a small letter.
    // A short name after that, such as "B&O", is not a reporting mark.
    lines().map(|line| {
        line.split(" | ")
            .take_while(|name| !name.contains(' ') && !name.chars().any(char::is_lowercase))
            .collect()
    })
}

/// Returns the name as it is written, the name with "and" for each "&", and the
/// name with "&" for each "and". People write a name in each of these ways.
pub fn spellings(name: &str) -> [String; 3] {
    let with_and = name.replace(" & ", " and ").replace('&', " and ");
    let with_ampersand = name.replace(" and ", " & ");
    [name.to_owned(), with_and, with_ampersand]
}

/// Returns true for two names of one railroad, such as "ATSF" and "Santa Fe".
/// Different reporting marks never match. If several railroads share a name, or
/// if a name is not on the list, the name matches only the same text.
///
/// ```
/// use railroad_names::is_same_railroad;
///
/// assert!(is_same_railroad("CP", "Canadian Pacific"));
/// assert!(is_same_railroad("CPAA", "Canadian Pacific"));
/// assert!(!is_same_railroad("CP", "CPAA"));
/// ```
pub fn is_same_railroad(first: &str, second: &str) -> bool {
    if first == second {
        return true;
    }

    let (first, second) = (with_and(first), with_and(second));
    let (Some(Some(one)), Some(Some(other))) = (NAMES.get(&first), NAMES.get(&second)) else {
        return false;
    };

    let are_different_marks = one.is_mark && other.is_mark && first != second;
    one.railroad == other.railroad && !are_different_marks
}

fn names_by_text() -> HashMap<String, Option<ListedName>> {
    let mut names = HashMap::new();

    for (railroad, (line, marks)) in lines().zip(reporting_marks()).enumerate() {
        for name in line.split(" | ") {
            let is_mark = marks.contains(&name);
            names
                .entry(with_and(name))
                .and_modify(|known: &mut Option<ListedName>| {
                    known.take_if(|known| known.railroad != railroad);
                })
                .or_insert(Some(ListedName { railroad, is_mark }));
        }
    }

    names
}

fn with_and(name: &str) -> String {
    let [_, with_and, _] = spellings(name);
    with_and
}

fn lines() -> impl Iterator<Item = &'static str> {
    FILE.lines().filter(|line| !line.starts_with('#'))
}

// If a name has more than one spelling, names.txt lists one of them. This
// function adds the others.
fn with_both_forms<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut all = Vec::new();

    for form in names.flat_map(spellings) {
        if !all.contains(&form) {
            all.push(form);
        }
    }

    all
}

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExample;
