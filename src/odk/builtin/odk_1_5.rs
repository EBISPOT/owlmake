//! The rules only the `odk-1.5` standard build has.
//!
//! Its recipes ask of the rebuild switches themselves (`if [ $(IMP) = true ]`), so a
//! module, a component or a pattern product has one rule whatever the switches are, and
//! only the mirrors have a conditional on theirs. The import modules are cut with the
//! repository's own updates (`../sparql/preprocess-module.ru` and the others beside it),
//! against a list of terms made for each.

use super::{Build, Config, ImportGroup, ImportProduct, PatternPipeline};

/// What each rebuild switch is assigned: a comment stands behind the word, so the
/// value ends in the blank before it.
pub(super) const ON: &str = "true ";

/// The updates that close every module.
const DECLARED: &str = "--update ../sparql/inject-subset-declaration.ru \
                        --update ../sparql/inject-synonymtype-declaration.ru";
const CLOSED: &str = "--update ../sparql/inject-subset-declaration.ru \
                      --update ../sparql/inject-synonymtype-declaration.ru \
                      --update ../sparql/postprocess-module.ru";

/// The annotation properties every module keeps, each as the option that names it.
const KEPT: &str = "$(patsubst %, --term %, $(ANNOTATION_PROPERTIES))";

/// Preparing a release: the release files, and the patterns, are copied to the root of
/// the repository, and what they were made of is removed.
pub(super) fn prepared_releases(b: &mut Build, c: &Config) {
    let patterns = if c.use_dosdps {
        "mkdir -p $(RELEASEDIR)/patterns && cp -rf $(PATTERN_RELEASE_FILES) $(RELEASEDIR)/patterns && "
    } else {
        ""
    };
    let copy = format!("rsync -R $(RELEASE_ASSETS) $(RELEASEDIR) && {patterns}");
    // One message, which runs on across the blanks that indent its second half.
    b.phony(
        "prepare_release",
        "all_odk",
        "",
        &[&format!(
            "{copy}rm -f $(CLEANFILES) && \
             echo \"Release files are now in $(RELEASEDIR) - now you should commit, push and make a release \
             \x20       on your git hosting site such as GitHub or GitLab\""
        )],
        &[],
    );
    b.phony(
        "prepare_initial_release",
        "all_assets",
        "",
        &[&format!(
            "{copy}rm -f $(patsubst %, ./%, $(CLEANFILES)) && cd $(RELEASEDIR) && git add $(RELEASE_ASSETS)"
        )],
        &[],
    );
    b.phony(
        "prepare_release_fast",
        "",
        "",
        &["$(MAKE) prepare_release IMP=false PAT=false MIR=false COMP=false"],
        &[],
    );
}

/// The import modules, each cut from its mirror against the terms it is asked for, and
/// the commands that make them again.
pub(super) fn modules(b: &mut Build, c: &Config) {
    let no_group = ImportGroup::empty();
    let g = c.import_group.as_ref().unwrap_or(&no_group);
    let properties = c.import_group.as_ref().and_then(|g| g.annotation_properties.as_ref());
    b.var("ANNOTATION_PROPERTIES", properties.map(|p| p.join(" ")).unwrap_or_default());
    // The terms a module covers: those its own list has, and those of the seed.
    let combined = "if [ $(IMP) = true ]; then cat $^ | grep -v ^# | sort | uniq >  $@; fi";
    b.rule(
        "$(IMPORTDIR)/%_terms_combined.txt",
        "$(IMPORTSEED) $(IMPORTDIR)/%_terms.txt",
        "",
        &[combined],
        &[],
    );
    if g.use_base_merging {
        b.var("ALL_TERMS_COMBINED", "$(patsubst %, $(IMPORTDIR)/%_terms_combined.txt, $(IMPORTS))");
        b.rule("$(IMPORTDIR)/merged_terms_combined.txt", "$(ALL_TERMS_COMBINED)", "", &[combined], &[]);
        merged_module(b, g);
    }
    let mirror_of = |id: &str| match g.use_base_merging {
        true => "$(MIRRORDIR)/merged.owl".to_string(),
        false => format!("$(MIRRORDIR)/{id}.owl"),
    };
    // The group's one rule, for a product of the group's kind…
    let terms = "$(IMPORTDIR)/$*_terms_combined.txt";
    let own_axioms = "remove --base-iri $(OBOBASE)\"/$(shell echo $* | tr a-z A-Z)_\" \
                      --axioms external --preserve-structure false --trim false";
    let preprocessed = "query -i $< --update ../sparql/preprocess-module.ru";
    let extract = |options: &str| format!("extract -T {terms} --force true --copy-ontology-annotations true {options}");
    let commands = match g.module_type.as_str() {
        _ if c.import_group.is_none() => None,
        "slme" => Some(format!(
            "{preprocessed} {} query {CLOSED}",
            extract(&format!("--individuals {} --method {}", g.slme_individuals, g.module_type_slme))
        )),
        "minimal" => Some(format!(
            "{preprocessed} {} {own_axioms} query {CLOSED} \
             remove {KEPT} -T {terms} --select complement --select \"classes individuals annotation-properties\"",
            extract("--method BOT")
        )),
        "mirror" => Some(format!("merge -i $< query --update ../sparql/preprocess-module.ru {CLOSED}")),
        "filter" => Some(format!(
            "merge -i $< query --update ../sparql/preprocess-module.ru {own_axioms} \
             remove {KEPT} -T {terms} --select complement query {CLOSED}"
        )),
        _ => None,
    };
    if let Some(commands) = commands {
        let needs = format!("{} $(IMPORTDIR)/%_terms_combined.txt", mirror_of("%"));
        b.rule("$(IMPORTDIR)/%_import.owl", &needs, "", &[&switched(&["IMP"], &commands)], &[]);
    } else if g.module_type == "custom" {
        b.rule("$(IMPORTDIR)/%_import.owl", &mirror_of("%"), "", &[&custom()], &[]);
    }
    b.precious("$(IMPORTDIR)/%_import.owl");
    if g.export_obo {
        b.rule(
            "$(IMPORTDIR)/%_import.obo",
            "$(IMPORTDIR)/%_import.owl",
            "",
            &["if [ $(IMP) = true ]; then $(ROBOT) convert --check false -i $< -f obo -o $@.tmp.obo && \
               mv $@.tmp.obo $@; fi"],
            &[],
        );
    }
    // …and a rule of its own for a large one and for one whose kind is stated.
    for p in g.products.iter().filter(|p| p.is_large || p.module_type.is_some()) {
        let target = format!("$(IMPORTDIR)/{}_import.owl", p.id);
        let (kind, mirror) = (p.module_type.as_deref().unwrap_or(&g.module_type), mirror_of(&p.id));
        if kind == "custom" {
            let has_mirror = g.use_base_merging || p.mirror_type.as_deref() != Some("no_mirror");
            b.rule(&target, if has_mirror { &mirror } else { "" }, "", &[&custom()], &[]);
            continue;
        }
        let terms = format!("$(IMPORTDIR)/{}_terms_combined.txt", p.id);
        // One of kind `slme` reads the switch of the large ones only where it is one.
        let switches: &[&str] = if p.is_large { &["IMP", "IMP_LARGE"] } else { &["IMP"] };
        let recipe = switched(switches, &module_commands(g, p, kind, &terms));
        b.rule(&target, &format!("{mirror} {terms}"), "", &[&recipe], &[]);
    }
    refresh_commands(b);
}

/// The one module of base merging, cut from every mirror merged.
fn merged_module(b: &mut Build, g: &ImportGroup) {
    let terms = "$(IMPORTDIR)/merged_terms_combined.txt";
    let recipe = if g.module_type == "slme" {
        let excluded: String =
            g.exclude_iri_patterns.iter().flatten().map(|p| format!("remove  --select \"{p}\" ")).collect();
        switched(
            &["IMP"],
            &format!(
                "merge -i $< {excluded}\
                 extract -T {terms} --force true --copy-ontology-annotations true --individuals {} --method {} \
                 remove {KEPT} -T {terms} --select complement --select annotation-properties \
                 query {CLOSED}",
                g.slme_individuals, g.module_type_slme
            ),
        )
    } else {
        format!(
            "echo \"ERROR: You have configured your default module type to be {}; this behavior {}\" && false",
            g.module_type,
            crate::odk::makefile::stated_under("imports")
        )
    };
    b.rule("$(IMPORTDIR)/merged_import.owl", &format!("$(MIRRORDIR)/merged.owl {terms}"), "", &[&recipe], &[]);
}

/// The commands that cut the module of one product, of the `kind` it has.
fn module_commands(g: &ImportGroup, p: &ImportProduct, kind: &str, terms: &str) -> String {
    // How a locality module is cut is the product's own to say where it states its
    // kind, and the group's where it does not.
    let method = match p.module_type {
        None => format!("--individuals {} --method {}", g.slme_individuals, g.module_type_slme),
        Some(_) => format!(
            "--individuals {} --method {}",
            p.slme_individuals.as_deref().unwrap_or("include"),
            p.module_type_slme.as_deref().unwrap_or("BOT")
        ),
    };
    let own_properties: String =
        p.annotation_properties.iter().flatten().map(|a| format!("--term {a} ")).collect();
    let own_axioms = format!("remove {}--axioms external --preserve-structure false --trim false", p.namespaces());
    let around = "--copy-ontology-annotations true --force true --method BOT";
    // A large mirror is cut as it is.
    let cut = match p.is_large {
        true => format!("extract -i $< -T {terms} {around}"),
        false => format!("query -i $< --update ../sparql/preprocess-module.ru extract -T {terms} {around}"),
    };
    match kind {
        "slme" if !p.is_large => format!(
            "query -i $< --update ../sparql/preprocess-module.ru \
             extract -T {terms} --copy-ontology-annotations true --force true {method} query {CLOSED}"
        ),
        "slme" | "fast_slme" => format!(
            "extract -i $< -T {terms} --force true  --copy-ontology-annotations true {method} query {CLOSED}"
        ),
        "filter" => {
            format!("{cut} {own_axioms} remove {KEPT} {own_properties}-T {terms} --select complement query {CLOSED}")
        }
        "mirror" if p.is_large => "merge -i $<".to_string(),
        "mirror" => format!("merge -i $< query --update ../sparql/preprocess-module.ru {CLOSED}"),
        "minimal" => format!(
            "{cut} {own_axioms} query {DECLARED} remove {KEPT} {own_properties}-T {terms} \
             --select complement --select \"classes individuals annotation-properties\""
        ),
        _ => unreachable!("module kind `{kind}` passed Config::check"),
    }
}

/// `commands` of the ontology command, closed as every module is, run where each of
/// `switches` is on.
fn switched(switches: &[&str], commands: &str) -> String {
    let on: Vec<String> = switches.iter().map(|flag| format!("[ $({flag}) = true ]")).collect();
    format!("if {}; then $(ROBOT) {commands} $(ANNOTATE_CONVERT_FILE); fi", on.join(" && "))
}

/// The recipe of a module that is the repository's own to make.
fn custom() -> String {
    format!(
        "echo \"ERROR: You have configured your default module type to be custom; this behavior {}\" && false",
        crate::odk::makefile::stated_under("imports")
    )
}

/// Making the modules again on request, each whether or not it is out of date.
fn refresh_commands(b: &mut Build) {
    let group = "all_imports -B";
    let one = "$(IMPORTDIR)/$*_import.owl -B";
    for (name, switches, what) in [
        ("refresh-imports", "IMP=true MIR=true PAT=false IMP_LARGE=true", group),
        ("no-mirror-refresh-imports", "IMP=true MIR=false PAT=false IMP_LARGE=true", group),
        ("refresh-imports-excluding-large", "IMP=true MIR=true PAT=false IMP_LARGE=false", group),
        ("refresh-%", "IMP=true IMP_LARGE=true MIR=true PAT=false", one),
        ("no-mirror-refresh-%", "IMP=true IMP_LARGE=true MIR=false PAT=false", one),
    ] {
        b.phony(name, "", "", &[&format!("$(MAKE) {switches} {what}")], &[]);
    }
}

/// The commands that make the components again, and the switch they give.
pub(super) fn component_commands(b: &mut Build) {
    b.var("COMP", ON);
    b.phony("all_components", "$(OTHER_SRC)", "", &[], &[]);
    let group = "all_components -B";
    let one = "$(COMPONENTSDIR)/$*.owl -B";
    for (name, switches, what) in [
        ("recreate-components", "COMP=true IMP=false MIR=true PAT=true IMP_LARGE=false", group),
        ("no-mirror-recreate-components", "COMP=true IMP=false MIR=false PAT=true IMP_LARGE=false", group),
        ("recreate-%", "COMP=true IMP=false IMP_LARGE=false MIR=true PAT=true", one),
        ("no-mirror-recreate-%", "COMP=true IMP=false IMP_LARGE=false MIR=false PAT=true", one),
    ] {
        b.phony(name, "", "", &[&format!("$(MAKE) {switches} {what}")], &[]);
    }
}

/// The components, each made in the way the configuration says. One it says nothing of is
/// kept as committed, and created empty if it is missing.
pub(super) fn components(b: &mut Build, c: &Config) {
    b.rule("$(COMPONENTSDIR)/%.owl", "", "$(COMPONENTSDIR)", &["test -f $@ || touch $@"], &[]);
    b.precious("$(COMPONENTSDIR)/%.owl");
    for p in c.component_products() {
        let file = p.filename.as_str();
        let target = format!("$(COMPONENTSDIR)/{file}");
        let stem = file.split('.').next().unwrap_or_default();
        let named = |stated: &Option<Vec<String>>, dir: &str, default: String| -> String {
            let files = stated.clone().unwrap_or_else(|| vec![default]);
            files.iter().map(|f| format!("$({dir})/{f}")).collect::<Vec<_>>().join(" ")
        };
        if let Some(source) = &p.source {
            fetched_component(b, c, p, source);
        } else if p.use_template {
            b.rule(
                &target,
                &named(&p.templates, "TEMPLATEDIR", format!("{stem}.tsv")),
                "",
                &[&format!(
                    "if [ $(COMP) = true ] ; then $(ROBOT) template {} $(patsubst %, --template %, $^) \
                     $(ANNOTATE_CONVERT_FILE); fi",
                    p.template_options.as_deref().unwrap_or("")
                )],
                &[],
            );
        } else if p.use_mappings {
            let [merged, converted] =
                ["merged.sssom.tsv", "converted.sssom.owl"].map(|made| format!("$(TMPDIR)/{file}-{made}"));
            b.rule(
                &target,
                &named(&p.mappings, "MAPPINGDIR", format!("{stem}sssom.tsv")),
                "",
                &[&format!(
                    "if [ $(COMP) = true ] ; then $(SSSOMPY) merge $^ --output {merged} && \
                     $(SSSOMPY) convert {merged} {} --output {converted} && \
                     $(ROBOT) merge -i {converted} $(ANNOTATE_CONVERT_FILE); fi",
                    p.sssom_tool_options.as_deref().unwrap_or("")
                )],
                &[],
            );
        } else {
            continue;
        }
        b.precious(&target);
    }
}

/// A component fetched from `source`, and replaced only when what was fetched has changed.
fn fetched_component(b: &mut Build, c: &Config, p: &super::ComponentProduct, source: &str) {
    let file = p.filename.as_str();
    let download = format!("component-download-{file}");
    let namespaces: String = match &p.base_iris {
        Some(iris) => iris.iter().map(|i| format!("--base-iri {i} ")).collect(),
        None => format!("--base-iri $(OBOBASE)/{} ", c.id.to_uppercase()),
    };
    let own_axioms = if p.make_base {
        format!("remove {namespaces}--axioms external --preserve-structure false --trim false ")
    } else {
        String::new()
    };
    b.phony(
        &download,
        "",
        "$(TMPDIR)",
        &[&format!(
            "if [ $(MIR) = true ] && [ $(COMP) = true ]; then $(ROBOT) merge -I {source} {own_axioms}\
             annotate --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) -o $(TMPDIR)/$@.owl; fi"
        )],
        &[],
    );
    let (fetched, before) = (format!("$(TMPDIR)/{download}.owl"), format!("$(TMPDIR)/{download}.tmp.owl"));
    b.rule(
        &format!("$(COMPONENTSDIR)/{file}"),
        &download,
        "",
        &[&format!(
            "if [ $(COMP) = true ]; then if cmp -s {fetched} {before} ; then echo \"Component identical.\"; \
             else echo \"Component is different, updating.\" && cp {fetched} {before} && \
             $(ROBOT) annotate -i {fetched} --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) -o $@; fi; fi"
        )],
        &[],
    );
}

/// The pattern products: the checks of the patterns, a module for each table of each of
/// the `pipelines` (its folder, the ending of its variables, its options), and the modules
/// merged into `definitions.owl`.
pub(super) fn patterns(b: &mut Build, c: &Config, pipelines: &[(String, String, String)]) {
    b.m.phony.insert("patterns".to_string());
    b.rule(
        "patterns dosdp",
        "",
        "",
        &[
            "echo \"Validating all DOSDP templates\"",
            "$(MAKE) dosdp_validation",
            "echo \"Building $(PATTERNDIR)/definitions.owl\"",
            "$(MAKE) $(PATTERNDIR)/pattern.owl $(PATTERNDIR)/definitions.owl",
        ],
        &[],
    );
    super::pattern_checks(b, c, &[]);
    b.phony(
        "update_patterns",
        "download_patterns",
        "",
        &["if [ -n \"$$(find $(TMPDIR) -type f -path '$(TMPDIR)/dosdp/*.yaml')\" ]; then \
           cp -r $(TMPDIR)/dosdp/*.yaml $(PATTERNDIR)/dosdp-patterns; fi"],
        &[],
    );
    // The patterns a repository takes from elsewhere, listed in `external.txt`.
    b.phony(
        "download_patterns",
        "",
        "",
        &[
            "if [ $(PAT) = true ]; then rm -f $(TMPDIR)/dosdp/*.yaml.1 || true; fi",
            "if [ $(PAT) = true ] && [ -s $(PATTERNDIR)/dosdp-patterns/external.txt ]; then \
             wget -i $(PATTERNDIR)/dosdp-patterns/external.txt --backups=1 -P $(TMPDIR)/dosdp; fi",
            "if [ $(PAT) = true ]; then rm -f $(TMPDIR)/dosdp/*.yaml.1 || true; fi",
        ],
        &[],
    );
    b.rule(
        "$(PATTERNDIR)/dospd-patterns/%.yml",
        "download_patterns",
        "",
        &["if [ $(PAT) = true ] ; then if cmp -s $(TMPDIR)/dosdp-$*.yml $@ ; then echo \"DOSDP templates identical.\"; \
           else echo \"DOSDP templates different, updating.\" && cp $(TMPDIR)/dosdp-$*.yml $@; fi; fi"],
        &[],
    );
    for (dir, v, options) in pipelines {
        let folder = format!("$(PATTERNDIR)/data/{dir}");
        let tables = format!("$(wildcard {folder}/*.tsv)");
        b.var(&format!("DOSDP_TSV_FILES_{v}"), tables.as_str());
        for (what, ending) in [("OWL", "ofn"), ("TERM", "txt")] {
            b.var(
                &format!("DOSDP_{what}_FILES_{v}"),
                format!("$(patsubst %.tsv, {folder}/%.{ending}, $(notdir {tables}))"),
            );
        }
        b.var(&format!("DOSDP_PATTERN_NAMES_{v}"), format!("$(strip $(patsubst %.tsv,%, $(notdir {tables})))"));
        // One `generate` writes every module of the pipeline.
        let (infile, template) = if dir == "default" { ("/", "") } else { ("", "/") };
        b.rule(
            &format!("$(DOSDP_OWL_FILES_{v})"),
            &format!("$(EDIT_PREPROCESSED) $(DOSDP_TSV_FILES_{v}) $(ALL_PATTERN_FILES)"),
            "",
            &[&format!(
                "if [ $(PAT) = true ] && [ \"${{DOSDP_PATTERN_NAMES_{v}}}\" ]; then \
                 $(DOSDPT) generate --catalog=$(CATALOG) \
                 --infile={folder}{infile} --template=$(PATTERNDIR)/dosdp-patterns{template} \
                 --batch-patterns=\"$(DOSDP_PATTERN_NAMES_{v})\" --ontology=$< {options} --outfile={folder}; fi"
            )],
            &[],
        );
    }
    // The terms each data table refers to.
    for (dir, _, _) in pipelines {
        b.rule(
            &format!("$(PATTERNDIR)/data/{dir}/%.txt"),
            &format!("$(PATTERNDIR)/dosdp-patterns/%.yaml $(PATTERNDIR)/data/{dir}/%.tsv"),
            "",
            &["if [ $(PAT) = true ]; then $(DOSDPT) terms --infile=$(word 2, $^) --template=$< \
               --obo-prefixes=true --outfile=$@; fi"],
            &[],
        );
    }
    let matched = |m: &PatternPipeline| {
        format!(
            "if [ $(PAT) = true ]; then $(DOSDPT) query --ontology=$< --catalog=$(CATALOG) --reasoner=elk {} \
             --batch-patterns=\"$(ALL_PATTERN_NAMES)\" --template=\"$(PATTERNDIR)/dosdp-patterns\" \
             --outfile=\"$(PATTERNDIR)/data/{}/\"; fi",
            m.dosdp_options, m.id
        )
    };
    for m in c.pattern_pipelines_group.iter().flat_map(|g| g.matches.iter().flatten()) {
        let target = format!("dosdp-matches-{}", m.id);
        b.rule(&target, &format!("{} $(ALL_PATTERN_FILES)", m.ontology), "", &[&matched(m)], &[]);
    }
    let each = |what: &str| -> String {
        pipelines.iter().map(|(_, v, _)| format!("$(DOSDP_{what}_FILES_{v}) ")).collect()
    };
    // With the patterns off, the committed definitions still name terms the imports
    // have to bring in.
    b.rule(
        "$(TMPDIR)/all_pattern_terms.txt",
        &format!("{}$(TMPDIR)/pattern_owl_seed.txt", each("TERM")),
        "",
        &["if [ $(PAT) = true ]; then cat $^ | sort | uniq > $@; else \
           $(ROBOT) query --use-graphs true -f csv -i $(PATTERNDIR)/definitions.owl \
           --query ../sparql/terms.sparql $@; fi"],
        &[],
    );
    b.rule(
        "$(TMPDIR)/pattern_owl_seed.txt",
        "$(PATTERNDIR)/pattern.owl",
        "",
        &["if [ $(PAT) = true ]; then \
           $(ROBOT) query --use-graphs true -f csv -i $< --query ../sparql/terms.sparql $@; fi"],
        &[],
    );
    // Every pattern as an ontology of its own…
    b.rule(
        "$(PATTERNDIR)/pattern.owl",
        "$(ALL_PATTERN_FILES)",
        "",
        &["if [ $(PAT) = true ]; then $(DOSDPT) prototype --obo-prefixes true \
           --template=$(PATTERNDIR)/dosdp-patterns --outfile=$@; fi"],
        &[],
    );
    // …and every generated module merged into the one file the release reads.
    let any_names: Vec<String> =
        pipelines.iter().map(|(_, v, _)| format!("[ \"${{DOSDP_PATTERN_NAMES_{v}}}\" ]")).collect();
    b.rule(
        "$(PATTERNDIR)/definitions.owl",
        each("OWL").trim_end(),
        "",
        &[&format!(
            "if [ $(PAT) = true ] && {} && [ $(PAT) = true ]; then $(ROBOT) merge $(addprefix -i , $^) \
             annotate --ontology-iri $(ONTBASE)/patterns/definitions.owl \
             --version-iri $(ONTBASE)/releases/$(TODAY)/patterns/definitions.owl \
             --annotation owl:versionInfo $(VERSION) -o definitions.ofn && mv definitions.ofn $@; fi",
            any_names.join(" || ")
        )],
        &[],
    );
}
