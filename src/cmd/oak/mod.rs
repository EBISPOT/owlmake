//! The commands of `runoak` that read an ontology's SQL database.
//!
//! The input is a database `om semsql make` writes (`X.db`, `sqlite:X.db`), or the
//! ontology it is written from (`sqlite:X.owl`), whose database then stands beside it and
//! is written again where the ontology is newer.

pub mod annotate;
pub mod diff_via_mappings;
pub mod lexmatch;
pub mod statistics;

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use rusqlite::{params_from_iter, Connection, OpenFlags, OptionalExtension};

/// What a term is called: its label, then its synonyms.
pub(super) const ALIASES: [&str; 7] = [
    "rdfs:label",
    "oio:hasRelatedSynonym",
    "oio:hasNarrowSynonym",
    "oio:hasExactSynonym",
    "oio:hasBroadSynonym",
    "skos:altLabel",
    "IAO:0000118",
];

/// The predicates that map a term to another.
pub(super) const MATCHES: [&str; 7] = [
    "skos:broadMatch",
    "skos:narrowMatch",
    "skos:closeMatch",
    "skos:exactMatch",
    "skos:relatedMatch",
    "oio:hasDbXref",
    "owl:sameAs",
];

/// An ontology's SQL database, open for reading.
pub(super) struct Ontology {
    db: Connection,
}

impl Ontology {
    pub(super) fn open(selector: &str) -> Result<Ontology> {
        let db = database(selector)?;
        if !db.is_file() {
            bail!("no such database `{}`", db.display());
        }
        let connection = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("opening {}", db.display()))?;
        Ok(Ontology { db: connection })
    }

    /// The rows `sql` gives for `values`, each made into what `read` takes from it.
    pub(super) fn rows<T>(
        &self,
        sql: &str,
        values: &[&str],
        read: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let mut statement = self.db.prepare_cached(sql)?;
        let rows = statement.query_map(params_from_iter(values), read)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn label(&self, id: &str) -> Result<Option<String>> {
        let mut statement = self.db.prepare_cached("SELECT value FROM rdfs_label_statement WHERE subject = ?")?;
        Ok(statement.query_row([id], |row| row.get(0)).optional()?.flatten())
    }

    /// The terms that have an identifier and are not obsolete.
    pub(super) fn terms(&self) -> Result<Vec<String>> {
        let sql = "SELECT id FROM node WHERE id NOT IN (SELECT id FROM deprecated_node)";
        let ids: Vec<Option<String>> = self.rows(sql, &[], |row| row.get(0))?;
        Ok(ids.into_iter().flatten().filter(|id| !id.starts_with("_:") && !id.starts_with("<urn:swrl")).collect())
    }

    /// Each mapping: the term, the predicate, and what the term is mapped to, an IRI without
    /// the brackets it stands in.
    pub(super) fn mappings(&self) -> Result<Vec<(String, String, String)>> {
        let sql = format!(
            "SELECT subject, predicate, coalesce(value, object) FROM statements WHERE predicate IN ({})",
            holes(MATCHES.len())
        );
        let mut rows: Vec<(String, String, String)> =
            self.rows(&sql, &MATCHES, |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        for (_, _, target) in &mut rows {
            if let Some(iri) = target.strip_prefix('<') {
                *target = iri.strip_suffix('>').unwrap_or(iri).to_string();
            }
        }
        Ok(rows)
    }

    /// The prefixes terms are shortened by, each with its namespace.
    pub(super) fn prefixes(&self) -> Result<Vec<(String, String)>> {
        self.rows("SELECT prefix, base FROM prefix", &[], |row| Ok((row.get(0)?, row.get(1)?)))
    }
}

/// `?, ?, …`, one for each of `count` values.
pub(super) fn holes(count: usize) -> String {
    vec!["?"; count].join(", ")
}

/// The database `selector` names. That of an ontology is written first where there is none,
/// or the ontology is newer.
fn database(selector: &str) -> Result<PathBuf> {
    let (scheme, path) = match selector.split_once(':') {
        Some((scheme, path)) => (Some(scheme), path),
        None => (None, selector),
    };
    let of = |extension: &str| path.ends_with(extension);
    match scheme {
        None | Some("sqlite") if of(".db") => Ok(PathBuf::from(path)),
        Some("sqlite") if of(".owl") => {
            let owl = Path::new(path);
            let db = owl.with_extension("db");
            let written = |path: &Path| std::fs::metadata(path).and_then(|file| file.modified());
            let of_owl = written(owl).with_context(|| format!("reading {path}"))?;
            if written(&db).map_or(true, |of_db| of_db < of_owl) {
                crate::semsql::make(&db)?;
            }
            Ok(db)
        }
        _ => bail!("unsupported input selector `{selector}` (sqlite:<file>.owl, sqlite:<file>.db or <file>.db)"),
    }
}
