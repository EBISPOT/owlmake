//! `map` — hybrid string→term mapping over a lexical, a semantic and a fuzzy
//! channel. Every candidate comes from the ontology data itself; there is no
//! curated-mappings channel.
//!
//! Each channel stamps an absolute confidence — one scale, so scores from different
//! channels are directly comparable and no weighted or rank-based fusion is needed
//! — and a suppression cascade then ranks them:
//!  * **lexical** — the text tagger run over the whole query: full coverage → 1.0
//!    (label) / 0.9 (synonym); partial → coverage·0.89.
//!    Dictionary from `--tagger-db` (published `.bin.gz` or `om text-tagger build`) or
//!    a transient in-memory build from `--input <ontology>`.
//!  * **semantic** — embed the query (same path as `om embeddings`), or take its vector
//!    from `--query-embeddings` (made elsewhere, e.g. by a GPU batch job) projected by
//!    `--pca-model` when the term vectors are OLS's reduced ones, and cosine over an
//!    `--embeddings` parquet; score `(cos+1)/2`, gated ≥ `--min-similarity`, ·0.89.
//!  * **fuzzy** (`--fuzzy`) — token-Jaccard over term text, ·0.70.
//!
//! Cascade: keep-best-embedding → drop-weak-when-best-strong → dedup-by-IRI →
//! best-per-target-ontology → priority tie-break → sort desc, truncate `--limit`.
//! With `--top-n N` the suppression steps are skipped to return a ranked shortlist
//! (dedup-by-IRI only, capped at N).
//!
//! The semantic channel is every query against every term vector. It reads the
//! vectors once per `LANES` queries, on every core (`RAYON_NUM_THREADS` sets how
//! many), and holds no more of the scores than can still reach the output.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;
use rayon::prelude::*;

use crate::cmd::embeddings;
use crate::cmd::extract_strings;
use crate::tag;

#[derive(ClapArgs)]
pub struct Args {
    /// File of query strings, one per line (a trailing tab-separated column, e.g. a
    /// property type, is ignored).
    #[arg(long)]
    pub queries: PathBuf,

    // --- lexical (tagger) dictionary source: one of these ---
    /// Prebuilt tagger DB (raw `.bin` or published `.bin.gz`).
    #[arg(long = "tagger-db")]
    pub tagger_db: Option<PathBuf>,
    /// Ontology to build a transient in-memory tagger from (when no --tagger-db).
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    /// Ontology id for the transient build (`--input`).
    #[arg(long = "ontology-id")]
    pub ontology_id: Option<String>,
    /// Defining base IRI(s) for the transient build. Repeatable.
    #[arg(long = "base-iri")]
    pub base_iri: Vec<String>,
    /// OBO preferred prefix for the transient build.
    #[arg(long = "preferred-prefix")]
    pub preferred_prefix: Option<String>,
    /// Word-boundary delimiter characters for the tagger.
    #[arg(long)]
    pub delimiters: Option<String>,
    /// Drop matches contained within a longer match (OLS `includeSubstrings=false`).
    #[arg(long = "no-substrings")]
    pub no_substrings: bool,

    // --- semantic (embedding) channel ---
    /// Embedding parquet (`om embeddings build`); enables the semantic channel.
    #[arg(long)]
    pub embeddings: Option<PathBuf>,
    /// Embedding model for the query.
    #[arg(long, default_value = embeddings::DEFAULT_MODEL)]
    pub model: String,
    #[arg(long = "base-url", default_value = embeddings::DEFAULT_BASE_URL)]
    pub base_url: String,
    #[arg(long = "api-key")]
    pub api_key: Option<String>,
    /// Query vectors made elsewhere: a parquet with `text_to_embed` and `embedding`
    /// (as `om embeddings embed`, or OLS's own embedder, writes), one row per query
    /// text. The semantic channel then calls no API. Every query must be present.
    #[arg(long = "query-embeddings")]
    pub query_embeddings: Option<PathBuf>,
    /// OLS's PCA model (`<model>_pca<k>.json`, published beside its `_pca<k>`
    /// parquets): projects each query vector before scoring, so full-width
    /// vectors can be searched against an `--embeddings` parquet of reduced ones.
    #[arg(long = "pca-model")]
    pub pca_model: Option<PathBuf>,
    /// Minimum embedding score (`(cos+1)/2`) to keep a semantic hit.
    #[arg(long = "min-similarity", default_value_t = 0.7)]
    pub min_similarity: f32,

    // --- fuzzy channel ---
    /// Enable the token-Jaccard fuzzy channel (owlmake extension; needs a term source).
    #[arg(long)]
    pub fuzzy: bool,

    // --- shared ---
    /// Target ontology id(s), priority-ordered; filters and tie-breaks results.
    #[arg(long = "target-ontology")]
    pub target_ontology: Vec<String>,
    /// Max candidates per query.
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
    /// Return the top-N ranked candidates instead of zooma's single-best dedup.
    /// Skips the suppression cascade (keepBestEmbedding / suppressWeak /
    /// keepBestPerTargetOntology) so a query can yield several ranked candidates
    /// per ontology — useful when a downstream stage selects among them. Caps
    /// output at N (overriding --limit). Default: off (zooma parity).
    #[arg(long = "top-n")]
    pub top_n: Option<usize>,
    /// Output format: table (default) or json.
    #[arg(short, long, default_value = "table")]
    pub format: String,
}

pub fn step(
    piped: Option<crate::model::Model>,
    args: &Args,
) -> Result<Option<crate::model::Model>> {
    run(args)?;
    Ok(piped)
}

/// A ranked mapping candidate.
#[derive(Clone)]
struct Candidate {
    iri: String,
    label: String,
    ontology_id: String,
    confidence: f32,
    channel: &'static str,
    matched: String,
}

fn run(args: &Args) -> Result<()> {
    // Queries.
    let qtext = std::fs::read_to_string(&args.queries)
        .with_context(|| format!("reading {}", args.queries.display()))?;
    let queries: Vec<String> = qtext
        .lines()
        .map(|l| l.split('\t').next().unwrap_or("").trim_end_matches('\r').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if queries.is_empty() {
        bail!("map: no queries in {}", args.queries.display());
    }
    if args.embeddings.is_none() && (args.query_embeddings.is_some() || args.pca_model.is_some()) {
        bail!("map: --query-embeddings and --pca-model need an --embeddings parquet to search");
    }

    // Lexical dictionary (tagger) — optional: skipped when no tagger source is
    // given but an --embeddings parquet is (semantic-/fuzzy-only mapping).
    let ac: Option<tag::ac::NerAc> = if args.tagger_db.is_some() || args.input.is_some() {
        Some(load_tagger(args)?)
    } else if args.embeddings.is_none() {
        bail!("map: provide a lexical source (--tagger-db or --input) and/or an --embeddings parquet");
    } else {
        None
    };
    let delimiters: Option<Vec<u8>> = args.delimiters.as_ref().map(|s| s.bytes().collect());

    // Term rows for the semantic + fuzzy channels (from the embeddings parquet).
    let term_rows: Vec<embeddings::Row> = match &args.embeddings {
        Some(p) => embeddings::read_rows(p)?,
        None => Vec::new(),
    };

    // Query vectors for the semantic channel, if enabled: precomputed, or embedded
    // through the API once for all queries; then projected to the term vectors'
    // space when a PCA model is given.
    let query_vecs: Option<Vec<Vec<f32>>> = if args.embeddings.is_some() {
        let mut vecs = if let Some(p) = &args.query_embeddings {
            let table = embeddings::read_query_vectors(p)?;
            let mut vecs = Vec::with_capacity(queries.len());
            let mut missing: Vec<&str> = Vec::new();
            for q in &queries {
                match table.get(q) {
                    Some(v) => vecs.push(v.clone()),
                    None => missing.push(q),
                }
            }
            if !missing.is_empty() {
                let shown: Vec<&str> = missing.iter().take(5).copied().collect();
                bail!(
                    "map: {} of {} queries have no vector in {} (e.g. {:?}); every query \
                     text must appear in its text_to_embed column",
                    missing.len(),
                    queries.len(),
                    p.display(),
                    shown
                );
            }
            vecs
        } else {
            let key = embeddings::resolve_api_key(args.api_key.as_deref())?;
            let base = args.base_url.trim_end_matches('/');
            let url = format!("{base}/embeddings");
            embeddings::embed_texts(&url, &key, &args.model, &queries, 2000)?
        };
        if let Some(p) = &args.pca_model {
            let pca = embeddings::PcaModel::load(p)?;
            vecs = vecs.iter().map(|v| pca.project(v)).collect::<Result<Vec<_>>>()?;
        }
        // The two sides must live in one space, or every cosine is meaningless.
        if let (Some(q), Some(t)) = (
            vecs.first(),
            term_rows.iter().find_map(|r| r.embedding.as_ref()),
        ) {
            if q.len() != t.len() {
                bail!(
                    "map: query vectors have {} dimensions but the term vectors in {} have {}; \
                     a reduced (`_pca<k>`) term parquet needs --pca-model, a full one does not",
                    q.len(),
                    args.embeddings.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
                    t.len()
                );
            }
        }
        Some(vecs)
    } else {
        None
    };

    // Precompute term norms + a fuzzy token index if needed.
    let term_norms: Vec<f32> = term_rows
        .iter()
        .map(|r| r.embedding.as_deref().map(embeddings::l2_norm).unwrap_or(0.0))
        .collect();
    let fuzzy_index = if args.fuzzy {
        Some(build_fuzzy_index(&term_rows))
    } else {
        None
    };

    let targets: HashSet<&str> = args.target_ontology.iter().map(|s| s.as_str()).collect();
    let semantic = match &query_vecs {
        Some(_) => Some(Semantic::new(&term_rows, &term_norms, &targets)?),
        None => None,
    };
    if let (Some(semantic), Some(vecs)) = (&semantic, &query_vecs) {
        status!(
            "map: {} queries against {} vectors of {} terms, {} queries a pass, on {} threads",
            vecs.len(),
            semantic.order.len(),
            semantic.starts.len() - 1,
            LANES,
            rayon::current_num_threads()
        );
    }
    let json = args.format.eq_ignore_ascii_case("json");

    let mut all_results: Vec<serde_json::Value> = Vec::new();
    for (block, block_queries) in queries.chunks(LANES).enumerate() {
        let first = block * LANES;
        let hits: Vec<Vec<Hit>> = match (&semantic, &query_vecs) {
            (Some(semantic), Some(vecs)) => semantic.search(
                &vecs[first..first + block_queries.len()],
                args.min_similarity,
                args.top_n,
            ),
            _ => vec![Vec::new(); block_queries.len()],
        };
        let ranked: Vec<Vec<Candidate>> = block_queries
            .par_iter()
            .zip(hits)
            .map(|(query, hits)| {
                let mut cands: Vec<Candidate> = Vec::new();

                // --- lexical channel (tagger over the whole query) ---
                if let Some(ac) = &ac {
                    let mut spans = tag::annotate_text(ac, query, delimiters.as_deref());
                    if args.no_substrings {
                        remove_substrings(&mut spans);
                    }
                    let qlen = query.len() as f32;
                    for e in spans {
                        let coverage = if qlen > 0.0 {
                            (e.end - e.start) as f32 / qlen
                        } else {
                            0.0
                        };
                        let is_synonym = e
                            .string_type
                            .as_deref()
                            .map(|t| !t.eq_ignore_ascii_case("LABEL"))
                            .unwrap_or(false);
                        let confidence = if coverage >= 1.0 {
                            if is_synonym {
                                0.90
                            } else {
                                1.00
                            }
                        } else {
                            coverage * 0.89
                        };
                        cands.push(Candidate {
                            iri: e.term_iri,
                            label: e.term_label,
                            ontology_id: e.ontology_id,
                            confidence,
                            channel: "lexical",
                            matched: query[e.start..e.end].to_string(),
                        });
                    }
                }

                // --- semantic channel ---
                cands.extend(hits.iter().map(|hit| hit.candidate(&term_rows)));

                // --- fuzzy channel ---
                if let Some(idx) = &fuzzy_index {
                    cands.extend(fuzzy_matches(query, idx, &term_rows));
                }

                // --- fuse: cascade + rank ---
                fuse(cands, &targets, &args.target_ontology, args.limit, args.top_n)
            })
            .collect();

        for (query, ranked) in block_queries.iter().zip(&ranked) {
            if json {
                all_results.push(serde_json::json!({
                    "query": query,
                    "candidates": ranked.iter().map(|c| serde_json::json!({
                        "confidence": c.confidence,
                        "iri": c.iri,
                        "label": c.label,
                        "ontology_id": c.ontology_id,
                        "channel": c.channel,
                        "matched": c.matched,
                    })).collect::<Vec<_>>(),
                }));
            } else {
                for c in ranked {
                    println!(
                        "{}\t{:.4}\t{}\t{}\t{}\t{}",
                        query, c.confidence, c.iri, c.label, c.ontology_id, c.channel
                    );
                }
            }
        }
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&all_results)?);
    }
    Ok(())
}

/// How many queries are compared with a term vector at once. Their dot products
/// are summed side by side, one element of every query at a time, so a vector is
/// read from memory once for all of them and the sums fill a processor's vector
/// registers. Each query's sum is still taken in element order: it is the number
/// `embeddings::dot` gives, to the bit.
const LANES: usize = 16;

/// Rows a thread scans before it reduces what it found: enough that handing the
/// work out costs nothing beside it, few enough that every core has a share of a
/// small table.
const CHUNK_ROWS: usize = 512;

/// A term's best row for one query.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hit {
    confidence: f32,
    /// Where the term stands among the terms searched: the order candidates of
    /// equal confidence are told apart by.
    term: u32,
    row: u32,
}

impl Hit {
    fn candidate(&self, rows: &[embeddings::Row]) -> Candidate {
        let r = &rows[self.row as usize];
        Candidate {
            iri: r.iri.clone(),
            label: r.label.clone(),
            ontology_id: r.ontology_id.clone(),
            confidence: self.confidence,
            channel: "semantic",
            matched: r.text_to_embed.clone(),
        }
    }
}

/// What the semantic channel searches: the rows that have a vector, the rows of
/// one term (`pk`) together, terms in the order the table first names them.
struct Semantic<'a> {
    rows: &'a [embeddings::Row],
    norms: &'a [f32],
    /// Row indices, a term's rows side by side and in table order.
    order: Vec<u32>,
    /// Where each term's rows start in `order`, and one past the last.
    starts: Vec<u32>,
    /// A number per distinct IRI, by row.
    iri: Vec<u32>,
    /// Whether a row's ontology is one asked for (every row, when none is).
    wanted: Vec<bool>,
    /// Ranges of terms, some `CHUNK_ROWS` rows each: what one thread scans.
    chunks: Vec<std::ops::Range<usize>>,
    /// What a sum of no numbers is: where `embeddings::dot` starts from.
    zero: f32,
}

impl<'a> Semantic<'a> {
    fn new(
        rows: &'a [embeddings::Row],
        norms: &'a [f32],
        targets: &HashSet<&str>,
    ) -> Result<Self> {
        if rows.len() >= u32::MAX as usize {
            bail!("map: {} term vectors are more than can be searched", rows.len());
        }
        let wanted: Vec<bool> = rows
            .iter()
            .map(|r| targets.is_empty() || targets.contains(r.ontology_id.as_str()))
            .collect();
        let mut iris: HashMap<&str, u32> = HashMap::new();
        let iri: Vec<u32> = rows
            .iter()
            .map(|r| {
                let next = iris.len() as u32;
                *iris.entry(r.iri.as_str()).or_insert(next)
            })
            .collect();

        // (term, row) for every row with a vector. A term none of whose rows is
        // in an ontology asked for cannot give a candidate, and is not searched.
        let mut terms: HashMap<&str, u32> = HashMap::new();
        let mut any_wanted: Vec<bool> = Vec::new();
        let mut keyed: Vec<(u32, u32)> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            if r.embedding.is_none() {
                continue;
            }
            let next = terms.len() as u32;
            let term = *terms.entry(r.pk.as_str()).or_insert(next);
            if term == next {
                any_wanted.push(false);
            }
            any_wanted[term as usize] |= wanted[i];
            keyed.push((term, i as u32));
        }
        keyed.retain(|(term, _)| any_wanted[*term as usize]);
        keyed.sort_unstable();

        let mut order: Vec<u32> = Vec::with_capacity(keyed.len());
        let mut starts: Vec<u32> = Vec::new();
        let mut last: Option<u32> = None;
        for (term, row) in keyed {
            if last != Some(term) {
                starts.push(order.len() as u32);
                last = Some(term);
            }
            order.push(row);
        }
        starts.push(order.len() as u32);

        let mut chunks = Vec::new();
        let mut from = 0;
        for term in 0..starts.len() - 1 {
            if (starts[term + 1] - starts[from]) as usize >= CHUNK_ROWS {
                chunks.push(from..term + 1);
                from = term + 1;
            }
        }
        if from < starts.len() - 1 {
            chunks.push(from..starts.len() - 1);
        }

        Ok(Semantic {
            rows,
            norms,
            order,
            starts,
            iri,
            wanted,
            chunks,
            zero: std::iter::empty::<f32>().sum(),
        })
    }

    /// For each of up to `LANES` queries, the hits that can reach the output:
    /// every term's best row for the query, where its score is at least
    /// `min_similarity` and its ontology one asked for, less those `fuse` is
    /// bound to drop (see `reduce`).
    fn search(&self, queries: &[Vec<f32>], min_similarity: f32, top_n: Option<usize>) -> Vec<Vec<Hit>> {
        let block = Block::new(queries, self.zero);
        let found: Vec<Vec<Vec<Hit>>> = self
            .chunks
            .par_iter()
            .map(|terms| self.scan(terms.clone(), &block, min_similarity, top_n))
            .collect();
        let mut hits: Vec<Vec<Hit>> = vec![Vec::new(); queries.len()];
        for chunk in found {
            for (query, mut some) in chunk.into_iter().enumerate() {
                hits[query].append(&mut some);
            }
        }
        for hits in &mut hits {
            self.reduce(hits, top_n);
        }
        hits
    }

    /// One thread's share of a search: the terms of a range against the block.
    fn scan(
        &self,
        terms: std::ops::Range<usize>,
        block: &Block,
        min_similarity: f32,
        top_n: Option<usize>,
    ) -> Vec<Vec<Hit>> {
        let queries = block.queries.len();
        let mut hits: Vec<Vec<Hit>> = vec![Vec::new(); queries];
        for term in terms {
            let rows = &self.order[self.starts[term] as usize..self.starts[term + 1] as usize];
            // The term's best score and row, a query at a time; no row yet.
            let mut best = [(f32::MIN, u32::MAX); LANES];
            for &i in rows {
                let Some(vector) = self.rows[i as usize].embedding.as_deref() else {
                    continue;
                };
                let dots = block.dots(vector);
                let norm = self.norms[i as usize];
                for q in 0..queries {
                    if !block.searched[q] {
                        continue;
                    }
                    let denom = block.norms[q] * norm;
                    if denom == 0.0 {
                        continue;
                    }
                    let cos = dots[q] / denom;
                    let score = (cos + 1.0) / 2.0;
                    let e = &mut best[q];
                    if e.1 == u32::MAX {
                        e.1 = i;
                    }
                    if score > e.0 {
                        *e = (score, i);
                    }
                }
            }
            for q in 0..queries {
                let (score, row) = best[q];
                if row == u32::MAX || score < min_similarity || !self.wanted[row as usize] {
                    continue;
                }
                hits[q].push(Hit {
                    confidence: score * 0.89,
                    term: term as u32,
                    row,
                });
            }
        }
        for hits in &mut hits {
            self.reduce(hits, top_n);
        }
        hits
    }

    /// Drop the hits `fuse` would drop whatever the other channels found, so
    /// that a query's hits are a handful and not a score per term. Dropping them
    /// from a part of the terms and then from the whole leaves what dropping
    /// them from the whole does.
    ///
    /// For a shortlist of `n`: of the hits of one IRI the strongest (the
    /// earliest term's, of equals) is the one kept; and a hit weaker than `n`
    /// kept ones is out of the first `n` whatever joins them. Hits level with
    /// the `n`-th stay: which of equals is listed is for `fuse` to say.
    /// Otherwise: only the hits within 0.005 of the best are kept.
    fn reduce(&self, hits: &mut Vec<Hit>, top_n: Option<usize>) {
        let Some(n) = top_n else {
            let best = hits.iter().map(|h| h.confidence).fold(f32::MIN, f32::max);
            if best > f32::MIN {
                hits.retain(|h| h.confidence >= best - 0.005);
            }
            return;
        };
        hits.sort_unstable_by(|a, b| {
            b.confidence.total_cmp(&a.confidence).then(a.term.cmp(&b.term))
        });
        let mut seen: HashSet<u32> = HashSet::new();
        let mut floor: Option<f32> = None;
        let mut kept = 0;
        hits.retain(|h| {
            if floor.is_some_and(|floor| h.confidence < floor) {
                return false;
            }
            if !seen.insert(self.iri[h.row as usize]) {
                return false;
            }
            kept += 1;
            if kept == n {
                floor = Some(h.confidence);
            }
            true
        });
    }
}

/// Up to `LANES` queries, laid out to be compared with one term vector at once.
struct Block<'a> {
    queries: &'a [Vec<f32>],
    norms: Vec<f32>,
    /// Whether a query has a direction to compare: a norm above zero.
    searched: Vec<bool>,
    /// The queries' elements side by side, `LANES` to a dimension (an unused lane
    /// is zeros): there when the queries are all of one width.
    interleaved: Option<Vec<f32>>,
    zero: f32,
}

impl<'a> Block<'a> {
    fn new(queries: &'a [Vec<f32>], zero: f32) -> Self {
        let width = queries.first().map_or(0, |q| q.len());
        let interleaved = queries.iter().all(|q| q.len() == width).then(|| {
            let mut m = vec![0.0f32; width * LANES];
            for (lane, q) in queries.iter().enumerate() {
                for (j, x) in q.iter().enumerate() {
                    m[j * LANES + lane] = *x;
                }
            }
            m
        });
        let norms: Vec<f32> = queries.iter().map(|q| embeddings::l2_norm(q)).collect();
        Block {
            queries,
            searched: norms.iter().map(|norm| *norm > 0.0).collect(),
            norms,
            interleaved,
            zero,
        }
    }

    /// The dot product of each query with `vector`: `embeddings::dot`'s number
    /// for the pair, a lane per query.
    fn dots(&self, vector: &[f32]) -> [f32; LANES] {
        let mut sums = [self.zero; LANES];
        match &self.interleaved {
            Some(m) => {
                for (q, x) in m.as_chunks::<LANES>().0.iter().zip(vector) {
                    for lane in 0..LANES {
                        sums[lane] += q[lane] * x;
                    }
                }
            }
            None => {
                for (lane, q) in self.queries.iter().enumerate() {
                    sums[lane] = embeddings::dot(q, vector);
                }
            }
        }
        sums
    }
}

/// Load the tagger: `--tagger-db` (raw/gz) or a transient in-memory build from `--input`.
fn load_tagger(args: &Args) -> Result<tag::ac::NerAc> {
    if let Some(db) = &args.tagger_db {
        let raw = std::fs::read(db).with_context(|| format!("reading {}", db.display()))?;
        let buf = if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
            use std::io::Read as _;
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut out)?;
            out
        } else {
            raw
        };
        return tag::ac::NerAc::from_buf(buf)
            .with_context(|| format!("loading tagger DB {}", db.display()));
    }

    // Transient build from an ontology.
    let input = args
        .input
        .as_deref()
        .context("map: provide --tagger-db or --input <ontology>")?;
    let ontology_id = args
        .ontology_id
        .as_deref()
        .context("map: --input requires --ontology-id")?;
    let base = extract_strings::base_iris(&args.base_iri, args.preferred_prefix.as_deref());
    if base.is_empty() {
        bail!("map: --input needs --base-iri and/or --preferred-prefix");
    }
    let common = crate::cmd::CommonArgs::default();
    let mut model = crate::cmd::take_or_load(None, Some(input), &common)?;
    common.apply(&mut model)?;
    let tsv = extract_strings::extract_tsv(
        &model,
        ontology_id,
        &base,
        &extract_strings::default_label_props(),
    )?;
    let ac = tag::build_from_tsv(std::io::Cursor::new(tsv), tag::DEFAULT_MIN_LEN)?;
    Ok(ac)
}

/// Token inverted index: token → indices into `rows` (over `text_to_embed`).
fn build_fuzzy_index(rows: &[embeddings::Row]) -> HashMap<String, Vec<usize>> {
    let mut idx: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        for tok in tokenize(&r.text_to_embed) {
            idx.entry(tok).or_default().push(i);
        }
    }
    idx
}

fn fuzzy_matches(
    query: &str,
    idx: &HashMap<String, Vec<usize>>,
    rows: &[embeddings::Row],
) -> Vec<Candidate> {
    let qtokens: HashSet<String> = tokenize(query).into_iter().collect();
    if qtokens.is_empty() {
        return Vec::new();
    }
    // Gather candidate rows sharing ≥1 token.
    let mut cand_rows: HashSet<usize> = HashSet::new();
    for t in &qtokens {
        if let Some(v) = idx.get(t) {
            cand_rows.extend(v.iter().copied());
        }
    }
    // Best Jaccard per pk.
    let mut best: HashMap<&str, (f32, &embeddings::Row)> = HashMap::new();
    for i in cand_rows {
        let r = &rows[i];
        let rtokens: HashSet<String> = tokenize(&r.text_to_embed).into_iter().collect();
        let inter = qtokens.intersection(&rtokens).count();
        if inter == 0 {
            continue;
        }
        let union = qtokens.len() + rtokens.len() - inter;
        let jaccard = inter as f32 / union as f32;
        let e = best.entry(&r.pk).or_insert((0.0, r));
        if jaccard > e.0 {
            *e = (jaccard, r);
        }
    }
    best.into_values()
        .filter(|(j, _)| *j > 0.0)
        .map(|(j, r)| Candidate {
            iri: r.iri.clone(),
            label: r.label.clone(),
            ontology_id: r.ontology_id.clone(),
            confidence: 0.70 * j,
            channel: "fuzzy",
            matched: r.text_to_embed.clone(),
        })
        .collect()
}

fn tokenize(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

/// Suppression cascade + rank. When `top_n` is set, the single-best suppression
/// steps (best-embedding, weak-tail, best-per-target-ontology) are skipped so
/// several ranked candidates per ontology survive; output is capped at `top_n`
/// (else `limit`).
fn fuse(
    mut cands: Vec<Candidate>,
    targets: &HashSet<&str>,
    target_order: &[String],
    limit: usize,
    top_n: Option<usize>,
) -> Vec<Candidate> {
    if cands.is_empty() {
        return cands;
    }
    // Hard ontology filter when targets are set.
    if !targets.is_empty() {
        cands.retain(|c| targets.contains(c.ontology_id.as_str()));
        if cands.is_empty() {
            return cands;
        }
    }

    let shortlist = top_n.is_some();

    if !shortlist {
        // Best embedding: among semantic results, keep only the top (ties within 0.005).
        let best_sem = cands
            .iter()
            .filter(|c| c.channel == "semantic")
            .map(|c| c.confidence)
            .fold(f32::MIN, f32::max);
        if best_sem > f32::MIN {
            cands.retain(|c| c.channel != "semantic" || c.confidence >= best_sem - 0.005);
        }

        // Weak tail: when the best is strong, drop the long tail below it.
        let best = cands.iter().map(|c| c.confidence).fold(f32::MIN, f32::max);
        let gap = if targets.is_empty() { 0.2 } else { 0.05 };
        if best >= 0.7 {
            cands.retain(|c| c.confidence >= best - gap);
        }
    }

    // Dedup by IRI: keep the highest-confidence candidate per IRI.
    let mut by_iri: HashMap<String, Candidate> = HashMap::new();
    for c in cands {
        match by_iri.get(&c.iri) {
            Some(existing) if existing.confidence >= c.confidence => {}
            _ => {
                by_iri.insert(c.iri.clone(), c);
            }
        }
    }
    let mut cands: Vec<Candidate> = by_iri.into_values().collect();

    // Best per target ontology (single-best mode only; a shortlist keeps several).
    if !shortlist && !targets.is_empty() {
        // Of an ontology's equals, the one whose IRI sorts first.
        let mut best_per: HashMap<String, Candidate> = HashMap::new();
        for c in cands {
            match best_per.get(&c.ontology_id) {
                Some(existing)
                    if existing.confidence > c.confidence
                        || (existing.confidence == c.confidence && existing.iri <= c.iri) => {}
                _ => {
                    best_per.insert(c.ontology_id.clone(), c);
                }
            }
        }
        cands = best_per.into_values().collect();
    }

    // Rank: confidence desc, then target-ontology priority.
    let prio = |ont: &str| -> usize {
        target_order
            .iter()
            .position(|t| t == ont)
            .unwrap_or(usize::MAX)
    };
    cands.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| prio(&a.ontology_id).cmp(&prio(&b.ontology_id)))
            .then_with(|| a.iri.cmp(&b.iri))
    });
    cands.truncate(top_n.unwrap_or(limit));
    cands
}

/// Drop tagger spans wholly contained within a longer span (`--no-substrings`), so
/// only the most specific match over a stretch of text survives.
fn remove_substrings(spans: &mut Vec<tag::Entity>) {
    let ranges: Vec<(usize, usize)> = spans.iter().map(|e| (e.start, e.end)).collect();
    let mut keep = vec![true; spans.len()];
    for i in 0..spans.len() {
        for j in 0..spans.len() {
            if i == j {
                continue;
            }
            // j strictly contains i (and is longer)
            let (si, ei) = ranges[i];
            let (sj, ej) = ranges[j];
            if sj <= si && ei <= ej && (ej - sj) > (ei - si) {
                keep[i] = false;
                break;
            }
        }
    }
    let mut it = keep.iter();
    spans.retain(|_| *it.next().unwrap());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that are the same every run.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % sides
        }

        fn real(&mut self) -> f32 {
            self.roll(2_000_001) as f32 / 1_000_000.0 - 1.0
        }
    }

    /// The semantic channel as it is defined: one query against every row, a
    /// term's best row kept, terms in the order the table first names them.
    fn plain(
        rows: &[embeddings::Row],
        norms: &[f32],
        query: &[f32],
        min_similarity: f32,
    ) -> Vec<Candidate> {
        let qn = embeddings::l2_norm(query);
        let mut best: Vec<(f32, &embeddings::Row)> = Vec::new();
        let mut at: HashMap<&str, usize> = HashMap::new();
        if qn > 0.0 {
            for (i, r) in rows.iter().enumerate() {
                let Some(emb) = &r.embedding else { continue };
                let denom = qn * norms[i];
                if denom == 0.0 {
                    continue;
                }
                let cos = embeddings::dot(query, emb) / denom;
                let score = (cos + 1.0) / 2.0;
                let e = *at.entry(&r.pk).or_insert_with(|| {
                    best.push((f32::MIN, r));
                    best.len() - 1
                });
                if score > best[e].0 {
                    best[e] = (score, r);
                }
            }
        }
        best.into_iter()
            .filter(|(score, _)| {
                let below = *score < min_similarity;
                !below
            })
            .map(|(score, r)| Candidate {
                iri: r.iri.clone(),
                label: r.label.clone(),
                ontology_id: r.ontology_id.clone(),
                confidence: score * 0.89,
                channel: "semantic",
                matched: r.text_to_embed.clone(),
            })
            .collect()
    }

    fn told(cands: &[Candidate]) -> Vec<(String, String, String, u32, &'static str, String)> {
        cands
            .iter()
            .map(|c| {
                (
                    c.iri.clone(),
                    c.label.clone(),
                    c.ontology_id.clone(),
                    c.confidence.to_bits(),
                    c.channel,
                    c.matched.clone(),
                )
            })
            .collect()
    }

    /// Each lane of a block's dot products is `embeddings::dot` of its query, to
    /// the bit: at widths that fill the lanes and that do not, for a full block
    /// and a part of one, and for queries of unequal widths.
    #[test]
    fn a_block_gives_each_query_its_own_dot_product() {
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        let zero: f32 = std::iter::empty::<f32>().sum();
        for width in [0usize, 1, 3, 16, 17, 100, 1000] {
            for count in [1usize, 2, 15, 16] {
                for uneven in [false, true] {
                    let queries: Vec<Vec<f32>> = (0..count)
                        .map(|q| {
                            let w = if uneven && q % 2 == 1 { width / 2 } else { width };
                            (0..w).map(|_| dice.real() * 1e3).collect()
                        })
                        .collect();
                    let block = Block::new(&queries, zero);
                    let one_width = queries.iter().all(|q| q.len() == queries[0].len());
                    assert_eq!(block.interleaved.is_some(), one_width);
                    for vector_width in [width, width + 3, width / 2] {
                        let vector: Vec<f32> = (0..vector_width).map(|_| dice.real()).collect();
                        let dots = block.dots(&vector);
                        for (lane, q) in queries.iter().enumerate() {
                            assert_eq!(
                                dots[lane].to_bits(),
                                embeddings::dot(q, &vector).to_bits(),
                                "width {width}, {count} queries, lane {lane}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// What `search` leaves of a query's hits gives the output the whole of the
    /// plain search gives, beside whatever the other channels found: over tables
    /// where scores tie, IRIs are shared between terms and ontologies, rows lack
    /// a vector or have a zero one, and a term's rows are apart; in both modes,
    /// with and without target ontologies.
    #[test]
    fn a_search_gives_the_output_of_the_plain_search() {
        let mut dice = Dice(0x2545_F491_4F6C_DD1D);
        let ontologies = ["a", "b", "c"];
        let mut compared = 0;
        let mut differed_from_unreduced = 0;
        for trial in 0..60 {
            // Few distinct small vectors: equal scores are common.
            let dims = 2 + dice.roll(3) as usize;
            let row_count = if trial % 6 == 0 { 1400 } else { 1 + dice.roll(90) as usize };
            let term_count = 1 + dice.roll(row_count as u64) as usize;
            let iri_count = 1 + dice.roll(term_count as u64 + 3) as usize;
            let rows: Vec<embeddings::Row> = (0..row_count)
                .map(|i| {
                    let term = dice.roll(term_count as u64);
                    embeddings::Row {
                        pk: format!("t{term}"),
                        ontology_id: ontologies[dice.roll(3) as usize].to_string(),
                        iri: format!("http://x.org/{}", dice.roll(iri_count as u64)),
                        label: format!("label {i}"),
                        text_to_embed: format!("text {i}"),
                        embedding: (dice.roll(12) != 0)
                            .then(|| (0..dims).map(|_| dice.roll(4) as f32 - 1.0).collect()),
                        ..Default::default()
                    }
                })
                .collect();
            let norms: Vec<f32> = rows
                .iter()
                .map(|r| r.embedding.as_deref().map(embeddings::l2_norm).unwrap_or(0.0))
                .collect();
            let queries: Vec<Vec<f32>> = (0..1 + dice.roll(40) as usize)
                .map(|_| (0..dims).map(|_| dice.roll(4) as f32 - 1.0).collect())
                .collect();
            let order: Vec<String> = match trial % 3 {
                0 => vec![],
                1 => vec!["a".to_string()],
                _ => vec!["b".to_string(), "a".to_string()],
            };
            let targets: HashSet<&str> = order.iter().map(|s| s.as_str()).collect();
            let top_n = [None, Some(1), Some(3), Some(50)][dice.roll(4) as usize];
            let min_similarity = [0.0, 0.5, 0.7, 0.9][dice.roll(4) as usize];
            let limit = 1 + dice.roll(10) as usize;

            let semantic = Semantic::new(&rows, &norms, &targets).unwrap();
            for (block, block_queries) in queries.chunks(LANES).enumerate() {
                let hits = semantic.search(block_queries, min_similarity, top_n);
                for (q, hits) in hits.iter().enumerate() {
                    let query = &queries[block * LANES + q];
                    // What another channel found first: of IRIs the table has,
                    // at confidences the semantic channel also gives.
                    let before: Vec<Candidate> = (0..dice.roll(4))
                        .map(|_| {
                            let r = &rows[dice.roll(row_count as u64) as usize];
                            Candidate {
                                iri: r.iri.clone(),
                                label: "from the tagger".to_string(),
                                ontology_id: ontologies[dice.roll(3) as usize].to_string(),
                                confidence: [1.0, 0.9, 0.89, 0.445, 0.667_5][dice.roll(5) as usize],
                                channel: "lexical",
                                matched: String::new(),
                            }
                        })
                        .collect();
                    let whole = plain(&rows, &norms, query, min_similarity);
                    let mut expected = before.clone();
                    expected.extend(whole.iter().cloned());
                    let mut got = before.clone();
                    got.extend(hits.iter().map(|h| h.candidate(&rows)));
                    if got.len() != expected.len() {
                        differed_from_unreduced += 1;
                    }
                    assert_eq!(
                        told(&fuse(got, &targets, &order, limit, top_n)),
                        told(&fuse(expected, &targets, &order, limit, top_n)),
                        "trial {trial}, query {q} of block {block}, top_n {top_n:?}, \
                         targets {order:?}, min_similarity {min_similarity}"
                    );
                    compared += 1;
                }
            }
        }
        // The comparison was of something: many queries, most of them with hits
        // the search had dropped.
        assert!(compared > 500, "{compared} queries compared");
        assert!(differed_from_unreduced > compared / 2, "{differed_from_unreduced} of {compared}");
    }
}
