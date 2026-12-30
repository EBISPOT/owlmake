//! The extended prefix maps: each entry is a prefix with its namespace and the synonyms that
//! resolve to it.
//!
//! They are data, and there is no way to derive them: owlmake carries the bytes or the map
//! does not exist. The maps of two releases of the ODK differ in hundreds of prefixes, so a
//! build has those of the release it writes as ([`crate::emulation`]).

use crate::emulation::Behaviour::{PrefixMapsOf1_6, PrefixMapsOf1_6_1};

/// The map a recipe copies out of the release's image, as it is there.
pub fn of_the_image() -> &'static str {
    match () {
        () if PrefixMapsOf1_6.is_reproduced() => OF_1_6,
        () if PrefixMapsOf1_6_1.is_reproduced() => include_str!("prefix_maps/odk-1.6.1.json"),
        () => include_str!("prefix_maps/odk-1.7.json"),
    }
}

/// The map `sssom parse` holds under `emulated`, which is not the one the image has as a file
/// but in ODK 1.6: it is of another day, and gives another namespace to a few prefixes.
pub fn of_parse(emulated: crate::emulation::Emulation) -> &'static str {
    match () {
        () if emulated.reproduces(PrefixMapsOf1_6) => OF_1_6,
        () if emulated.reproduces(PrefixMapsOf1_6_1) => include_str!("prefix_maps/sssom-0.4.18.json"),
        () => include_str!("prefix_maps/sssom-0.4.22.json"),
    }
}

const OF_1_6: &str = include_str!("prefix_maps/odk-1.6.json");
