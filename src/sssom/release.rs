//! The ODK release the set commands write as, and with them the ontology database,
//! `babelon merge`, `kgx transform`, `kgcl:mint` and `arq`.
//!
//! What a set command writes depends on more than its input: `sssom parse` gives the
//! prefixes of the terms it meets the namespaces of a list it holds, and that list, like
//! the prefix map a recipe copies out of the image, is another one in each release. So is
//! what the relation graph of a database is made from, and the order of what `arq` answers. A plan
//! names the release it writes as (`emulate_odk_version`); one that names none, and a
//! command run by hand, have the current one's conventions.

use std::sync::atomic::{AtomicU8, Ordering};

/// A release of the ODK, by what its set commands and its ontology database write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Release {
    /// ODK 1.6, and any before it.
    V1_6_0,
    /// ODK 1.6.1.
    V1_6_1,
    /// ODK 1.7, the current one.
    V1_7,
}

static CURRENT: AtomicU8 = AtomicU8::new(Release::V1_7 as u8);

impl Release {
    /// The release of a build that states `odk`, or, where it states none, `robot`, the
    /// version of a tool one of them has.
    pub fn stated(odk: Option<(u32, u32, u32)>, robot: Option<(u32, u32, u32)>) -> Release {
        match (odk, robot) {
            (Some(odk), _) if odk < (1, 6, 1) => Release::V1_6_0,
            (Some(odk), _) if odk < (1, 7, 0) => Release::V1_6_1,
            (None, Some(robot)) if robot < (1, 9, 9) => Release::V1_6_0,
            (None, Some(robot)) if robot < (1, 9, 11) => Release::V1_6_1,
            _ => Release::V1_7,
        }
    }

    /// The release this process writes as.
    pub fn current() -> Release {
        match CURRENT.load(Ordering::Relaxed) {
            0 => Release::V1_6_0,
            1 => Release::V1_6_1,
            _ => Release::V1_7,
        }
    }

    /// Have this process write as this release. `build::set_emulation` is the one that
    /// says so, as it does of every convention a version decides.
    pub fn set(self) {
        CURRENT.store(self as u8, Ordering::Relaxed);
    }

    /// The extended prefix map a recipe copies out of the release's image, as it is there.
    ///
    /// It is data, and there is no way to derive it: owlmake carries the bytes or the map
    /// does not exist. Each entry is a prefix with its namespace and the synonyms that
    /// resolve to it. The maps of two releases differ in hundreds of prefixes.
    pub fn image_prefix_map(self) -> &'static str {
        match self {
            Release::V1_6_0 => include_str!("prefix_maps/odk-1.6.json"),
            Release::V1_6_1 => include_str!("prefix_maps/odk-1.6.1.json"),
            Release::V1_7 => include_str!("prefix_maps/odk-1.7.json"),
        }
    }

    /// The extended prefix map `sssom parse` holds in the release, which is not the one
    /// the image has as a file but in ODK 1.6: it is of another day, and gives another
    /// namespace to a few prefixes.
    pub fn parse_prefix_map(self) -> &'static str {
        match self {
            Release::V1_6_0 => self.image_prefix_map(),
            Release::V1_6_1 => include_str!("prefix_maps/sssom-0.4.18.json"),
            Release::V1_7 => include_str!("prefix_maps/sssom-0.4.22.json"),
        }
    }

    /// Whether the header of a table has a character outside ASCII as it is, and not as
    /// its escape.
    pub fn writes_unicode(self) -> bool {
        self >= Release::V1_7
    }

    /// Whether the relation graph of an ontology database ([`crate::semsql::relgraph`])
    /// follows the range of a property, and an axiom with an `only` or an at-most
    /// restriction in it.
    pub fn graph_follows_ranges_and_limits(self) -> bool {
        self >= Release::V1_6_1
    }

    /// Whether a command says of each mapping what its set says of them all as it reads
    /// the set, and lifts what every mapping says into the set's header as it writes one.
    pub fn lifts_shared_slots(self) -> bool {
        self >= Release::V1_6_1
    }

    /// Whether `babelon merge` writes a row that stands twice in its tables once.
    pub fn merges_identical_rows(self) -> bool {
        self >= Release::V1_6_1
    }

    /// Whether `arq` orders its answers and lays out a graph as it does before ODK 1.7.
    pub fn answers_as_the_early_arq(self) -> bool {
        self < Release::V1_7
    }

    /// Whether `rdfs:subClassOf` has an inverse, `sssom:superClassOf`.
    pub fn inverts_subclasses(self) -> bool {
        self < Release::V1_7
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_told_by_the_version_a_build_states() {
        for (odk, robot, release) in [
            (Some((1, 5, 4)), Some((1, 9, 7)), Release::V1_6_0),
            (Some((1, 6, 0)), Some((1, 9, 8)), Release::V1_6_0),
            (Some((1, 6, 1)), Some((1, 9, 10)), Release::V1_6_1),
            (Some((1, 7, 0)), Some((1, 9, 11)), Release::V1_7),
            (None, Some((1, 9, 7)), Release::V1_6_0),
            (None, Some((1, 9, 10)), Release::V1_6_1),
            (None, Some((1, 9, 11)), Release::V1_7),
            (None, None, Release::V1_7),
        ] {
            assert_eq!(Release::stated(odk, robot), release, "{odk:?} {robot:?}");
        }
    }
}
