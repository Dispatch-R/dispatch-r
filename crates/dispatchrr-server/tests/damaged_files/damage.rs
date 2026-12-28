//! Damages the contents of a file at random places.
//!
//! The crate proptest makes the random values. This module only puts them into
//! the file. We also looked at these tools:
//!
//! - The crates `mutatis`, `bolero`, and `arbtest` cannot stop a test that
//!   loops forever under `cargo test`.
//! - The tool `cargo-fuzz` needs a nightly version of
//!   [Rust](https://www.rust-lang.org/).

use std::ops::Range;

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::{Index, select};

/// These pieces of text often cause trouble for a program that reads files.
const TROUBLE: [&str; 13] = [
    "\"",
    "<",
    ">",
    "&#0;",
    "{",
    "[",
    "\n",
    "-1",
    "1e999",
    "99999999999999999999",
    "null",
    "é",
    "🚂",
];

/// Puts new bytes in place of some bytes of a file.
#[derive(Debug, Clone)]
pub struct Damage {
    place: Index,
    lost: Lost,
    new: Vec<u8>,
}

#[derive(Debug, Clone)]
enum Lost {
    /// The file loses this many bytes.
    Bytes(usize),
    /// The new bytes replace an equal number of old bytes. The length of the
    /// file stays the same.
    SameLength,
    /// The file loses a word or a number. If the rest of the file is still
    /// valid, the reader gets past its first checks.
    Word,
}

impl Arbitrary for Damage {
    type Parameters = ();
    type Strategy = BoxedStrategy<Self>;

    fn arbitrary_with((): ()) -> Self::Strategy {
        let lost = prop_oneof![
            1 => (0_usize..2000).prop_map(Lost::Bytes),
            1 => Just(Lost::SameLength),
            8 => Just(Lost::Word),
        ];

        let new = prop_oneof![
            3 => Just(Vec::new()),
            1 => vec(any::<u8>(), 1..5),
            // After a power loss, part of a file can be all zeros.
            1 => (1_usize..600).prop_map(|length| vec![0; length]),
            6 => "[0-9A-Za-z]{1,3}".prop_map(String::into_bytes),
            3 => select(&TROUBLE[..]).prop_map(|text| text.as_bytes().to_vec()),
        ];

        (any::<Index>(), lost, new)
            .prop_map(|(place, lost, new)| Self { place, lost, new })
            .boxed()
    }
}

/// Returns the contents of a file after all the listed damage.
pub fn damaged(contents: &[u8], list: &[Damage]) -> Vec<u8> {
    let mut contents = contents.to_vec();

    for damage in list {
        let place = damage.place.index(contents.len() + 1);

        let range = match damage.lost {
            Lost::Bytes(length) => place..place + length,
            Lost::SameLength => place..place + damage.new.len(),
            Lost::Word => word_after(&contents, place),
        };

        let end = range.end.min(contents.len());
        contents.splice(range.start..end, damage.new.iter().copied());
    }

    contents
}

/// Finds the first word or number that starts at `place` or after it.
fn word_after(contents: &[u8], place: usize) -> Range<usize> {
    let first = |from: usize, in_word: bool| {
        let mut bytes = contents.iter().enumerate().skip(from);
        let found = bytes.find(|(_, byte)| byte.is_ascii_alphanumeric() == in_word);
        found.map_or(contents.len(), |(place, _)| place)
    };

    let start = first(place, true);
    start..first(start, false)
}
