//! Every behaviour owlmake has only for the ODK release a build emulates.
//!
//! An entry says whose behaviour it is, what kind, in which releases, what the tool does and
//! what owlmake does without emulation. A **fault** is a release's only once its tool was run
//! and seen to have it. The conventions are here with the faults, and marked: one way of
//! asking for a release leaves no second place where a fault could stand unlisted, and which
//! of the two a behaviour is stays a word to change here and nothing in the code.

use super::Kind::{Convention, Fault};
use super::Release::{self, V1_5, V1_5_1, V1_6, V1_6_1, V1_7};
use super::Tool::{self, *};
use super::Wrong::*;
use super::Kind;

/// One behaviour a release has.
#[derive(Debug)]
pub struct Entry {
    pub behaviour: Behaviour,
    /// The behaviour, as the page heads it.
    pub name: &'static str,
    pub kind: Kind,
    pub tool: Tool,
    pub(super) releases: &'static [Release],
    pub tool_does: &'static str,
    pub owlmake_does: &'static str,
}

const EVERY: &[Release] = &[V1_6, V1_6_1, V1_7];
const SINCE_1_6_1: &[Release] = &[V1_6_1, V1_7];
const UP_TO_1_6_1: &[Release] = &[V1_6, V1_6_1];
const BEFORE_1_6: &[Release] = &[V1_5, V1_5_1];

/// What ODK 1.6 has and no release before it, each of which has an entry of its own beside
/// it.
pub(super) const OF_1_6_ALONE: &[Behaviour] = &[Behaviour::OboContextOf1_6];

macro_rules! behaviours {
    ($($behaviour:ident($name:literal): $kind:expr, $tool:expr, $releases:expr; $tool_does:literal; $owlmake_does:literal;)*) => {
        /// A behaviour of the list, by which code asks for it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Behaviour {
            $(#[doc = $tool_does] $behaviour,)*
        }

        /// The list.
        pub const LIST: &[Entry] = &[
            $(Entry {
                behaviour: Behaviour::$behaviour,
                name: $name,
                kind: $kind,
                tool: $tool,
                releases: $releases,
                tool_does: $tool_does,
                owlmake_does: $owlmake_does,
            },)*
        ];
    };
}

behaviours! {
    // ROBOT.
    OboLosesIndividuals("Individuals in an OBO file"): Fault(Loses), Robot, EVERY;
        "Writes no frame for an individual: its type is lost, and what relates it to another is left to `owl-axioms`.";
        "Writes an `[Instance]` frame for each named individual.";
    OboReadingStopsAtInstance("Reading an OBO file with `[Instance]` frames"): Fault(Loses), Robot, EVERY;
        "Stops at the first `[Instance]` frame and keeps what stands before it.";
        "Reads the frame and what follows it.";
    OboMergesDefinitions("Several definitions of one class, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Writes the parts of all of them as those of one, and leaves out a part OBO has no line for, or what of it the line does not hold.";
        "Writes one definition that OBO can state as the lines of the class, and every other in `owl-axioms`.";
    OboRefusesInverses("The inverse of a relation, in an OBO file"): Fault(Refuses), Robot, EVERY;
        "Refuses an ontology that says a class is below `inverse R some X`, or what the range of an inverse is.";
        "Writes the statement in `owl-axioms`.";
    OboLosesRelationAxioms("Three or more equal or disjoint relations, and the domain of a relation, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Names the first and the last of the relations, and leaves out a domain that is not a class with a name. Of three disjoint classes it writes the first two as a line, beside all of them in `owl-axioms`.";
        "Writes such a statement in `owl-axioms`.";
    OboViewTakesEveryDefinition("Definitions under a `logical-definition-view-relation`, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Writes a definition by another relation as one by that relation, and leaves out one of another form.";
        "Writes such a definition in `owl-axioms`, as the two subclass statements it consists of: a reader takes any definition for one by that relation. owlmake reads the two as the definition.";
    OboIdsNameOtherAddresses("Short names in an OBO file"): Fault(Changes), Robot, EVERY;
        "Shortens an address by its last part alone, so that a file has one name for two classes, or a name that reads back as another address.";
        "Writes a short name only where it reads back as the address, and any other address in full. The header has an `idspace:` line for each other namespace the ontology has terms in, so that their names are short too.";
    OboRunsIntoComments("An exclamation mark in a text, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Writes it as it is, and a reader takes what follows it for a comment.";
        "Writes it as `\\!`.";
    OboLosesAnnotations("Annotations without a line of their own, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Leaves out those of anything but a class or a relation, those with an unnamed individual for their value, `owl:deprecated \"false\"`, and a date or an `oboInOwl:id` that is not what the line has. Writes one of a property with the name of a line, such as `oboInOwl:is_a`, as that line, which says an axiom or cannot be read. Writes one whose value is an address as a `relationship`, which says an axiom, where the property is no metadata tag to a reader.";
        "Writes `is_obsolete: false`, such a date as a `property_value`, and the others in `owl-axioms`.";
    OboSimplifiesValues("Languages, addresses and annotated annotations, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Writes a text without its language, a text where the line has an address and an address where it has a text, and nothing of what annotates an annotation.";
        "Writes the whole statement in `owl-axioms`, and the line too where a person reads the same in it. A label that is an address has none.";
    OboLosesDeclarations("What is declared and not used, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Leaves out the declaration.";
        "Writes a frame with the `id` of a class, a relation or an individual, and any other declaration in `owl-axioms`.";
    OboRefusedIsEmpty("The file of a refused conversion to OBO"): Fault(Invalid), Robot, EVERY;
        "Leaves an empty file, which reads as an ontology that says nothing.";
        "Leaves no file.";
    OboOnlyInAnAndIsSome("`only` inside an `and`, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Writes a class below `R some X and R only Y` with `relationship: R Y`, which reads as `R some Y`.";
        "Writes `relationship: R Y {all_only=\"true\"}`.";
    OboAxiomsAreAxiomsAlone("What `owl-axioms` says of a line, when an OBO file is read"): Fault(Loses), Robot, EVERY;
        "Passes over the annotations of the ontology there, and has a label twice that a line says and `owl-axioms` says with its language. Gives a subset without a description an empty comment.";
        "Reads the annotations, and takes the statement of `owl-axioms` in the place of the line's. Gives such a subset no comment.";
    OboLinesBreak("Characters that break a line of an OBO file"): Fault(Invalid), Robot, EVERY;
        "Writes them as they are: the spaces of `replaced_by: General Research Use`, a quote or a brace in a cross-reference, a carriage return, the line break of a label in a remark that names a class, a brace in a text that `owltools` writes without quotes. No reader takes the file, ROBOT included.";
        "Escapes what OBO has an escape for, and writes a statement whose value is more than the word its line holds in `owl-axioms`. A carriage return, which OBO has no way to write, becomes a line break, with a warning.";
    OboReadingLosesDescriptions("The description of a reference, read from an OBO file"): Fault(Loses), Robot, EVERY;
        "Drops it where the reference stands in a list, `def: \"text\" [A:1 \"described\"]`, and leaves it out of a list it writes.";
        "Reads it as the label of the reference, and writes it.";
    OboReadingLosesRelationLines("What a relation is defined by and related to, read from an OBO file"): Fault(Loses), Robot, EVERY;
        "Drops the `intersection_of`, `union_of` and `relationship` lines of a relation, and what stands behind the first name in a line of a metadata tag.";
        "Reads each as an annotation by the property of its tag, since OWL has no statement for it, and writes it as the line it was.";
    OboReadingLosesMetadataParents("The parent of a metadata tag, read from an OBO file"): Fault(Loses), Robot, EVERY;
        "Drops the `is_a` line of a relation that has `is_metadata_tag: true`.";
        "Reads it as an annotation property below another, and writes that as the line.";
    OboReadingMakesUpDates("A date there is not, in the header of an OBO file"): Fault(Changes), Robot, EVERY;
        "Reads `date: 32:13:2020 10:11` as 1 February 2021.";
        "Refuses the file and names the date.";
    GraphLosesIndividualsRelations("An individual's relation to a class, in OBO Graphs JSON"): Fault(Loses), Robot, EVERY;
        "Leaves out that an individual is an instance of `p some F`.";
        "Writes the edge from the individual to F by p, as it does for a class.";
    GraphLosesNestedAnnotations("Annotations of a synonym or a definition, in OBO Graphs JSON"): Fault(Loses), Robot, &[V1_6];
        "Leaves out what annotates the axiom of a synonym, a cross-reference or another property value, such as its source.";
        "Writes it as the `meta` of that element.";
    GraphShortensDefinitions("A definition a graph has no place for, in OBO Graphs JSON"): Fault(Changes), Robot, EVERY;
        "Writes the definition without that part: `X = A and R some (B and C)` as `X = A`, which says that the two are the same.";
        "Leaves the whole definition out, and says so.";
    GraphLosesParentsInAnAnd("A class or an individual below `A and B`, in OBO Graphs JSON"): Fault(Loses), Robot, EVERY;
        "Writes no edge to A or to B.";
        "Writes an edge to each member of the `and`.";
    GraphLosesStatements("Statements a graph has a place for, in OBO Graphs JSON"): Fault(Loses), Robot, EVERY;
        "Leaves out that an annotation property or a data property is below another, the domain of a data property, a definition that is one `some`, an equivalence of two names and a definition, and the annotations of an unnamed individual.";
        "Writes them, as the edges, the definitions and the property values they are.";
    GraphLosesAxiomAnnotations("Annotations of a definition or a property chain, in OBO Graphs JSON"): Fault(Loses), Robot, EVERY;
        "Leaves out what annotates the axiom of a logical definition or a chain, and the cross-references that annotate a property value.";
        "Writes them as the `meta` and the `xrefs` of that entry.";
    GraphKeepsTheLastLabel("Several labels or text definitions of a term, in OBO Graphs JSON"): Fault(Loses), Robot, EVERY;
        "Keeps the last, in whatever language it is, and loses the others.";
        "Has one in no language or in English for the label, and the others among the property values.";
    GraphRefusesUnnamedIndividuals("Unnamed individuals and inverse properties, in OBO Graphs JSON"): Fault(Refuses), Robot, EVERY;
        "Refuses an ontology that has an axiom or itself annotated with an unnamed individual, or that states the domain or the range of an inverse property.";
        "Writes the individual's node id as the value, and says that it leaves the domain or the range out.";
    ManchesterLosesAnnotations("Annotations of some axioms, in Manchester syntax"): Fault(Loses), Robot, EVERY;
        "Leaves out what annotates the definition of a datatype, a disjoint union, that two properties are inverse, and what is above an annotation property, its domain and its range.";
        "Writes it, ahead of the item it annotates.";
    ManchesterFramesAnInverse("The inverse of an inverse property, in Manchester syntax"): Fault(Invalid), Robot, EVERY;
        "States that R is the inverse of `inverse (S)` in a frame of `inverse (S)` too, which no reader of the syntax takes.";
        "States it in the frame of R.";
    AddressesHoldAnyCharacter("Addresses with a space, `<` or `>` in them, in Turtle, OWL/XML and Manchester syntax"): Fault(Invalid), Robot, EVERY;
        "Writes such an address as it is: `<http://example.org/a b>` is no Turtle, and no reader takes the file.";
        "Writes `<http://example.org/a%20b>`, and says so.";
    StrictPassesOverAnRdfsClass("A name that is only an `rdfs:Class` or an `rdf:Property`, under `--strict`"): Fault(Loses), Robot, EVERY;
        "Declares nothing for `:B a rdfs:Class`, and says nothing of it.";
        "Fails, and names the statement among those that could not be parsed.";
    XmlDeclaresAnyPrefix("Prefixes XML cannot declare, in RDF/XML"): Fault(Invalid), Robot, EVERY;
        "Declares every prefix of the ontology, also `1n` or an `xml` of another namespace, and no XML reader takes the file.";
        "Leaves such a prefix out, and makes another where a property needs one.";
    XmlHoldsAnyCharacter("Characters XML does not have, in RDF/XML and OWL/XML"): Fault(Invalid), Robot, EVERY;
        "Writes a control character of a text as it is, and no XML reader takes the file.";
        "Fails and names the character and where it stands, since no XML document can hold it.";
    HermitLosesChains("Property chains and transitive properties, with HermiT"): Fault(Loses), Robot, EVERY;
        "Leaves out relations that follow from a chain or a transitive property, where another property is above it, equivalent to it or its inverse. Which ones depends on the whole IRIs of the properties: of one ontology, `reason -r hermit` finds that an eyelid disease is a disease of the head when the property that says where a disease is located is `http://x/disease_location`, and not when it is `http://www.ebi.ac.uk/efo/EFO_0000784`.";
        "Finds every relation that follows.";
    SmallUnionsAreNotReadable("A disjoint union of one class or of none, in functional syntax and in the `owl-axioms` of an OBO file"): Fault(Invalid), Robot, EVERY;
        "Writes `DisjointUnion(:V :B)` and `DisjointUnion(:U )`. The syntax asks for two classes, and no reader takes the file, its own included.";
        "Names the one class twice, `DisjointUnion(:V :B :B)`. States the union of none as what it says, `EquivalentClasses(:U owl:Nothing)`, and says so.";
    UnnamedPairsAreLost("Two expressions that are disjoint or equivalent, in Manchester syntax"): Fault(Loses), Robot, EVERY;
        "Leaves the axiom out where neither of the two is a named class.";
        "Writes it in a `DisjointClasses:` or an `EquivalentClasses:` section of its own.";
    JfactLosesTheHierarchy("`reduce --named-classes-only true` with the `jfact` reasoner"): Fault(Loses), Robot, EVERY;
        "Removes every `SubClassOf` between two named classes, except between two that nothing can be in.";
        "Removes those another way through the hierarchy says too, as it does with `hermit`.";
    QueriesFindNumbersByValue("Numbers and dates written in two ways, in a query"): Fault(Changes), Robot, EVERY;
        "Finds `2.50` and `2.500` where a pattern asks for `2.5`, and joins two patterns by them. An `OPTIONAL` or a `MINUS` that is answered on its own, and a `VALUES` after a pattern, join a number as it is written.";
        "Joins a number, a date or a boolean as it is written in every part of a query, as SPARQL does. A `FILTER` compares them by value.";
    QueryMakesAnyIri("`IRI()` of a text that is no IRI, in a query"): Fault(Invalid), Robot, EVERY;
        "Makes an IRI of any text, such as `http://ex/a b`, which no reader of the answer takes.";
        "Makes none, so the variable stays unbound, as SPARQL has it.";
    QueryTakesAnyLanguage("`STRLANG()` with a text that is no language tag, in a query"): Fault(Invalid), Robot, EVERY;
        "Writes the text as the tag, `\"a\"@x y`, which no reader of the answer takes.";
        "Gives nothing.";
    QueryDistinctDropsWhatStandsBefore("A solution found twice before a `SELECT DISTINCT` subquery"): Fault(Loses), Robot, EVERY;
        "Gives it once: with a class `:a` that has `:k \"x\"`, `?s a owl:Class { ?s :k ?k } UNION { ?s :k ?k } { SELECT DISTINCT ?n { ?m :n ?n } }` has one row for each `?n`.";
        "Gives it twice, as SPARQL does: the subquery drops repeats of its own rows alone.";
    QueryComputesOtherValues("Values a query of ROBOT gets wrong"): Fault(Changes), Robot, EVERY;
        "`ROUND()` gives 9.2E18 for infinity and for any greater number, and 0 for `NaN`; `YEAR()` gives 44 for the year -44; `xsd:long(true)` is an `xsd:integer`; `SUBSTR(\"abc\", 0)` leaves the last character out.";
        "Gives the number rounded, the year with its sign, a value of the datatype that is asked for, and the text to its end.";
    QueryHasNoFlagX("The flag `x` of `REGEX()` and `REPLACE()` in a query"): Fault(Refuses), Robot, EVERY;
        "Refuses the query.";
        "Leaves the blanks of the pattern out.";
    ReasonLosesEquality("Classes that are below each other, in `reason`"): Fault(Loses), Robot, EVERY;
        "Removes the axioms that put two classes below each other as redundant, also where no other axiom says that the two are equal.";
        "Keeps them, unless an axiom states the two equal.";
    ReduceLosesParents("The parents of a class that is below itself or equal to another, in `reduce`"): Fault(Loses), Robot, EVERY;
        "Removes a parent that a class has as well as the class it is equal to, from both, and every other parent of a class that is stated to be below itself. With `--named-classes-only` it removes what puts two classes below each other.";
        "Keeps them, unless another parent of the class is below them, or an axiom states the two equal.";
    RelaxReadsAtMostAsSome("`max` in `relax`"): Fault(Changes), Robot, EVERY;
        "States that a class defined by `R max 1 X` is below `R some X`, though it may have none.";
        "States nothing for it.";
    RelaxPutsAClassBelowItself("A class defined by itself, in `relax`"): Fault(Changes), Robot, EVERY;
        "States that a class defined as `C and R some X` under its own name C is below itself.";
        "States what the rest of the definition says, `R some X`.";
    MireotTurnsRelationsRound("Relations in a MIREOT module of a branch"): Fault(Changes), Robot, EVERY;
        "Goes up from the object property of `--branch-from-term` in place of down, and states each relation it comes to as below the one it came from.";
        "Brings the relations that are below it, each below those the ontology has it below.";
    MireotLabelsTheTermBetween("The labels of a MIREOT module with `--intermediates none`"): Fault(Loses), Robot, EVERY;
        "Annotates the term next to the last of a branch, which the module does not hold, in place of the last. It does so of the term next to an upper term too.";
        "Annotates the terms the module holds.";
    MaterializedIsThrownAway("`materialize --create-new-ontology true`"): Fault(Loses), Robot, EVERY;
        "Writes the input as it was, and nothing of what it materialized.";
        "Writes an ontology that holds what it materialized, and nothing else.";
    ReasonMarksSubclassesAlone("`reason --annotate-inferred-axioms true` with axioms other than subclass axioms"): Fault(Refuses), Robot, EVERY;
        "Refuses to mark an inferred type, an equivalence or a relation of an individual as inferred, and writes nothing.";
        "Marks each axiom it infers.";
    AxiomAnnotationReplacesOthers("What an axiom is annotated with before `annotate --axiom-annotation`"): Fault(Loses), Robot, EVERY;
        "Puts the new annotation in the place of every other, so that of several new ones the last is left.";
        "Adds each to those the axiom has.";
    AxiomAnnotationIsForSubclassesAlone("The axioms `annotate --axiom-annotation` takes"): Fault(Refuses), Robot, EVERY;
        "Refuses an ontology that has any axiom but subclass axioms, such as the declaration of a class.";
        "Annotates every axiom.";
    AxiomAnnotationTakesThreeValues("The values of `annotate --axiom-annotation`"): Fault(Refuses), Robot, EVERY;
        "Asks for three, and reads those of all the options together as pairs of a property and a value. A single annotation cannot be given.";
        "Asks for two, a property and a value, and takes a third as well.";
    RenameReplacesABaseAnywhere("An address that holds a base twice, in `rename --prefix-mappings`"): Fault(Changes), Robot, EVERY;
        "Puts the new base in the place of the old one wherever the address has it.";
        "Puts it at the start of the address, and leaves the rest.";
    RepairStopsAtAnObsoleteTerm("A term replaced by one that is obsolete itself, in `repair`"): Fault(Changes), Robot, EVERY;
        "Has the obsolete replacement used in the place of the term.";
        "Goes on to what replaces that one, until a term is not obsolete. Where there is none, it says so and leaves the term where it is used.";
    UpdateDropsPrefixes("Prefixes after `query --update`"): Convention, Robot, &[V1_6];
        "Writes only the prefixes a name of the updated ontology uses.";
        "Keeps the prefixes of the document.";
    DiffListsByKind("The layout of a Markdown or an HTML diff"): Convention, Robot, BEFORE_1_6;
        "Lists the changes of a frame by the kind of their axioms alone.";
        "Lists them by the axioms as they are written.";
    OboContextOf1_5("The built-in prefix map of ROBOT 1.9.5"): Convention, Robot, &[V1_5];
        "Shortens and expands CURIEs by the map ROBOT 1.9.5 has, without `AfPO`, `GALLONT`, `OCCO` and `SLSO`.";
        "Uses the map of ROBOT 1.9.11.";
    OboContextOf1_5_1("The built-in prefix map of ROBOT 1.9.6 and 1.9.7"): Convention, Robot, &[V1_5_1];
        "Shortens and expands CURIEs by the map ROBOT 1.9.6 and 1.9.7 have, without `BMONT`.";
        "Uses the map of ROBOT 1.9.11.";
    OboContextOf1_6("The built-in prefix map of ROBOT 1.9.8"): Convention, Robot, &[V1_6];
        "Shortens and expands CURIEs by the map ROBOT 1.9.8 has.";
        "Uses the map of ROBOT 1.9.11.";
    OboContextOf1_6_1("The built-in prefix map of ROBOT 1.9.9 and 1.9.10"): Convention, Robot, &[V1_6_1];
        "Shortens and expands CURIEs by the map ROBOT 1.9.9 and 1.9.10 have, where `CHEMINF`, `FMA`, `MAMO` and `SWO` are OBO namespaces.";
        "Uses the map of ROBOT 1.9.11.";
    CopiedSetsHaveRoom("The order of what a set holds, such as the qualifiers of an OBO clause"): Convention, Robot, UP_TO_1_6_1;
        "Runs on Java 11, which makes the copy of a hash set with room for one more, so 12, 24 or 48 members come in another order.";
        "Has the order of Java 21, on which ODK 1.7 runs.";

    // The plugins of ROBOT.
    MintOverlooksImports("IDs `kgcl:mint` takes for free"): Fault(Changes), RobotPlugins, UP_TO_1_6_1;
        "Gives a new term an ID that a term of an imported ontology has.";
        "Leaves out the IDs of the imports.";
    ObsoletePropertyStaysInUse("Replacing an annotation property with `odk:obsolete-replace`"): Fault(Loses), RobotPlugins, SINCE_1_6_1;
        "Leaves what is annotated with the obsolete property as it is.";
        "Has the replacement there.";
    ReplacementIsNamedInAText("`term replaced by` as `odk:obsolete-replace` writes it"): Fault(Changes), RobotPlugins, SINCE_1_6_1;
        "Names the replacement by a text, the last part of its IRI.";
        "Names it by its IRI.";
    ImportedLabelsAreUnknown("Labels of imported terms in a KGCL change"): Fault(Refuses), RobotPlugins, EVERY;
        "Refuses a change that names a term by a label only an import gives it.";
        "Finds the term.";
    MovedAxiomsAreBare("Annotations of the axioms `uberon:merge-species` moves"): Fault(Loses), RobotPlugins, EVERY;
        "Drops what annotates an axiom of a species' class, such as its source, when it states the axiom of the class for all species. A label it adds the species to loses its language too.";
        "Keeps them.";
    MergedSetsLoseEveryId("The `oboInOwl:id` of a class, in `uberon:merge-equivalent-sets` and `owltools --merge-equivalence-sets`"): Fault(Loses), RobotPlugins, EVERY;
        "Removes that of every class, merged or not.";
        "Removes that of a class that another one takes the place of.";
    OneHasPartOfTwoIsRead("A phenotype that is equal to two `has part` expressions, in `upheno:extract-upheno-relations`"): Fault(Loses), RobotPlugins, EVERY;
        "States the relations that follow from one of them.";
        "States those of both.";
    ChangesNameOwnTermsAlone("Terms of an import in `kgcl:apply` and `kgcl:store`"): Fault(Refuses), RobotPlugins, EVERY;
        "Knows none of them, and rejects a change that names one: a synonym of it, an edge from it or by it, and since ODK 1.7 an edge to it. The command ends well.";
        "Makes the change. What an import itself says stays.";
    EdgesGoToUnknownClasses("`create edge` to a class there is not, in `kgcl:apply`"): Fault(Changes), RobotPlugins, UP_TO_1_6_1;
        "Makes the edge, so that a misspelt address is a new class of the ontology.";
        "Rejects the change and names the class.";
    DeletedTermsStayAsValues("Annotations whose value is a term that `kgcl:apply` deletes"): Fault(Changes), RobotPlugins, EVERY;
        "Leaves them, so they name a term there is not.";
        "Removes them with the term.";
    OneOfSeveralIsRemoved("Removing a definition or a synonym that a term has several times"): Fault(Changes), RobotPlugins, EVERY;
        "Removes one of those in no language, and leaves the others.";
        "Removes every one the change is about.";

    // OWLTools.
    OnlyIsWrittenAsSome("`only` in an OBO file of `owltools` or `ontology-release-runner`"): Fault(Changes), Owltools, EVERY;
        "Writes a class below `R only X` as `relationship: R X`, which reads as `R some X`.";
        "Writes `relationship: R X {all_only=\"true\"}`.";
    VocabularyIdsLoseTheAddress("An `owl:`, `rdf:`, `rdfs:` or `xsd:` id in an OBO file that `owltools` or `ontology-release-runner` reads"): Fault(Changes), Owltools, EVERY;
        "Reads `rdfs:seeAlso` as `http://purl.obolibrary.org/obo/rdfs_seeAlso`, a property of its own, and `owl:Thing` as a class.";
        "Reads the property and the class these are.";
    IdspacesNameNothing("The `idspace:` lines of an OBO file that `owltools` or `ontology-release-runner` reads"): Fault(Changes), Owltools, EVERY;
        "Reads `EFO:1` as `http://purl.obolibrary.org/obo/EFO_1`, whatever the file says that `EFO` stands for.";
        "Reads it as the address the file says.";
    DifferencesLoseTheirAnnotations("What annotates a statement that individuals are different, in RDF/XML and Turtle of `owltools`"): Fault(Loses), Owltools, EVERY;
        "Leaves the annotations out.";
        "Writes them.";
    SamenessIsReifiedOnce("What annotates a statement that three individuals or more are the same, in RDF/XML and Turtle of `owltools`"): Fault(Invalid), Owltools, EVERY;
        "Writes one annotation block that names every two of them at once, which no reader takes for an annotation of the statement.";
        "Writes a block for each two.";
    HeaderAnnotationsLoseTheirOwn("What annotates an annotation of the ontology, in RDF/XML and Turtle of `owltools`"): Fault(Loses), Owltools, EVERY;
        "Leaves it out.";
        "Writes it.";
    ReplacedClassesLoseTheirTexts("The comments and definitions of a class `--obsolete-replace` obsoletes"): Fault(Loses), Owltools, EVERY;
        "Removes them.";
        "Leaves them with the class.";
    ReplacementsAreBelowThemselves("What the ontology says of a class and its replacement together, after `--obsolete-replace`"): Fault(Changes), Owltools, EVERY;
        "Says it of the replacement alone, which is then below itself.";
        "Leaves it out.";
    ReplacementsAreTexts("What `--obsolete-replace` states as `term replaced by`"): Fault(Changes), Owltools, EVERY;
        "The id of the replacement, as a text.";
        "Its address.";
    SubsetsStateOtherRelations("How the classes of a subset are related, in `ontology-release-runner`"): Fault(Changes), Owltools, EVERY;
        "Leaves a class below nothing where the classes it is below are below each other, and writes `R some X` for `R only X` and for `R max 1 X`.";
        "Writes the class below each of them, `R only X` as it is, and nothing for `R max 1 X`, as `--extract-ontology-subset` does.";
    SimpleLosesParentsAcrossOthers("A class whose parent is of another ontology, in the `simple` file of `ontology-release-runner`"): Fault(Loses), Owltools, EVERY;
        "Leaves it below nothing, though that parent is below a class of the ontology.";
        "Writes it below that class, and relates it as the subsets do.";
    OwltoolsManchesterPairsIndividuals("Individuals that are the same or different, in Manchester syntax of `owltools`"): Fault(Loses), Owltools, EVERY;
        "Leaves out what annotates that two are the same or different, and states that three are the same as three statements about two.";
        "Writes each statement as it is, with its annotations.";

    // SSSOM-Java.
    DirectEquivalenceIsLost("`sssom:inject --direct` with a mapping of `owl:equivalentClass`"): Fault(Loses), SssomJava, EVERY;
        "States the object equivalent to itself, which says nothing: only the declaration of the object is left.";
        "States the subject and the object equivalent.";
    VariableOfARuleIsUnknown("A variable a rule of `sssom-cli` sets"): Fault(Loses), SssomJava, EVERY;
        "Does not know the variable without a `set_var()` ahead of the rules: `%{V}` stands for nothing, also for the mappings the rule gives it a value for.";
        "Fills in the value the rule gives it.";
    UnfitValueEmptiesTheSlot("A value a slot cannot have, filled in from a mapping"): Fault(Loses), SssomJava, EVERY;
        "Empties the slot: `assign(\"mapping_date\", \"%{subject_label}\")` takes the date away where the label is none.";
        "Leaves the value that was there.";
    ListSplitsAtEveryBar("An item with a `|` in a list of a mapping set"): Fault(Changes), SssomJava, UP_TO_1_6_1;
        "Writes the `|` as it is, so that the item reads back as two.";
        "Writes it as `\\|`, and reads that as part of the item.";
    LogicalMatchingJustification("The match type `Logical` of an early mapping set"): Fault(Changes), SssomJava, UP_TO_1_6_1;
        "Reads it as `semapv:LogicalMatching`, a justification there is not.";
        "Reads it as `semapv:LogicalReasoning`.";
    NumberIsNotTakenAway("Taking a number off a mapping"): Fault(Changes), SssomJava, UP_TO_1_6_1;
        "Leaves a confidence as it is where a rule assigns it an empty value.";
        "Takes it off the mapping.";
    PlaceholderOfNothing("A placeholder no mapping has a value for"): Fault(Changes), SssomJava, &[V1_6];
        "Writes the placeholder itself, `%{name}`, into the text.";
        "Writes nothing in its place.";
    SetIsNotDescribed("The ontology made of a mapping set"): Fault(Loses), SssomJava, &[V1_6];
        "Leaves it without the identifier of the set and without what the set says of itself.";
        "Gives it the identifier for its IRI, and annotates it.";
    SidesAreClassesToo("The kind of the two sides of a mapping"): Fault(Changes), SssomJava, UP_TO_1_6_1;
        "Takes each side for a class, also where the set says it is a property.";
        "Takes it for what the set says it is, and for a class where it says nothing.";
    SssomJavaOf1_6("The rules and the slots SSSOM-Java has in ODK 1.6"): Convention, SssomJava, &[V1_6];
        "Knows the slots, functions and arguments of its version: `check_subject_existence()`, `%{subject_curie}` and a third argument of `set_var()`, and no `%{serial}`, `%{hash}` or `record_id`. It annotates an axiom with the slots' own names, and orders mappings by the values alone.";
        "Knows those of SSSOM-Java 1.13.5.";
    SssomJavaOf1_6_1("The options, rules and formats SSSOM-Java has up to ODK 1.6.1"): Convention, SssomJava, UP_TO_1_6_1;
        "Knows the options, functions, slots and formats of its version: `edit()`, the long `%{hash}`, a quoted `sssom_version`, and no compressed file, `confidence()` filter or `review_date`. It knows the inverse of fewer predicates.";
        "Knows those of SSSOM-Java 1.13.5.";
    KeyStatedTwiceIsLost("A key that the header of a mapping set states twice"): Fault(Loses), SssomJava, EVERY;
        "Takes the last of its values, the address of a prefix among them, and says nothing of the others.";
        "Refuses the set and names the key.";

    // sssom.
    KeyStatedTwiceIsLostInParse("A key that the header of a mapping set states twice, in the `sssom` commands"): Fault(Loses), Sssom, EVERY;
        "Takes the last of its values, the address of a prefix among them, and says nothing of the others.";
        "Refuses the set and names the key.";
    NegatedMappingIsAnAxiom("A mapping with the modifier `Not`, in the OWL output of `sssom`"): Fault(Changes), Sssom, EVERY;
        "States what the mapping denies as an axiom of the ontology, like any other mapping.";
        "Makes no axiom of it. The mapping is an annotation of the ontology, with its modifier.";
    NegationIsLostInJson("A mapping with the modifier `Not`, in a concept map and in OntoPortal JSON"): Fault(Changes), Sssom, EVERY;
        "Writes it without the modifier, so that it says the opposite.";
        "Writes the modifier as a `modifierExtension` of the concept map. OntoPortal JSON has no way to say it, so owlmake refuses the set and names the mapping.";
    NegationIsNoDifference("A mapping with the modifier `Not`, in `sssom dedupe` and `sssom merge -R true`"): Fault(Loses), Sssom, EVERY;
        "Takes it for a repetition of the same mapping without the modifier, and drops the one of the two that has the lower confidence or the weaker predicate.";
        "Keeps both. A denied mapping repeats one that denies the same.";
    NullWordsAreEmpty("The words `NA`, `None`, `null` and `nan` in a mapping set, in the `sssom` commands"): Fault(Loses), Sssom, EVERY;
        "Reads a cell that holds one of 18 such words as an empty one, so a label `None` is lost.";
        "Reads the word. In a column of numbers it is no number, and the cell is empty.";
    MergedSetsLoseTheirLicence("The licence of the sets `sssom merge` puts together"): Fault(Loses), Sssom, SINCE_1_6_1;
        "Writes that the licence is unspecified, also where all the sets have the same.";
        "Writes the licence all the sets have. Where they have several, each mapping has the one of its set.";
    TurtleSaysNaN("A mapping with no confidence, in Turtle"): Fault(Changes), Sssom, &[V1_6_1];
        "Says that its confidence is `NaN` where another mapping of the set has one.";
        "Says nothing of it.";
    ZeroIsNoNumber("A confidence of zero, in SSSOM JSON"): Fault(Loses), Sssom, EVERY;
        "Leaves a number out of a mapping where it is zero, its confidence or its similarity.";
        "Writes it.";
    ConceptMapHoldsAnyText("Terms with no label and predicates FHIR has no code for, in a concept map"): Fault(Invalid), Sssom, EVERY;
        "Writes an empty `display` for such a term, and the predicate itself as the `equivalence`. FHIR allows neither.";
        "Leaves the `display` out, and writes `equivalent` for `owl:equivalentClass` and `relatedto` for any other.";
    OntoportalTakesTheSetsDate("The date and the creators of a mapping, in OntoPortal JSON"): Fault(Changes), Sssom, EVERY;
        "Gives a mapping the date of its set for its own, and writes a comma between every two letters of the creators it has itself.";
        "Gives it its own date and creators.";
    OntoportalLosesSharedSources("A source a set states for all its mappings, in OntoPortal JSON"): Fault(Loses), Sssom, EVERY;
        "Leaves it out.";
        "Writes it with each mapping.";
    SetSchemaOf1_6("The version of the SSSOM schema in ODK 1.6"): Convention, Sssom, &[V1_6];
        "Reads and writes a set by the first version of the schema: its slots and its nine justifications, `pav:authoredOn` for a mapping's date, and an address as a text.";
        "Uses the version ODK 1.7 has.";
    SetSchemaOf1_6_1("The version of the SSSOM schema up to ODK 1.6.1"): Convention, Sssom, UP_TO_1_6_1;
        "Has no `review_date` and no `reviewer_agreement`.";
        "Uses the version ODK 1.7 has.";
    PrefixMapsOf1_6("The prefix map of ODK 1.6"): Convention, Sssom, &[V1_6];
        "Shortens and expands CURIEs by the extended prefix map of its image.";
        "Uses the maps of ODK 1.7.";
    PrefixMapsOf1_6_1("The prefix maps of ODK 1.6.1"): Convention, Sssom, &[V1_6_1];
        "Shortens and expands CURIEs by the extended prefix map of its image, and `sssom parse` by the one it holds itself.";
        "Uses the maps of ODK 1.7.";
    HeaderEscapesUnicode("Characters outside ASCII in the header of a set"): Convention, Sssom, UP_TO_1_6_1;
        "Writes each as its YAML escape.";
        "Writes it as it is.";
    SharedSlotsStayWhereTheyAre("What all the mappings of a set have alike"): Convention, Sssom, &[V1_6];
        "Leaves a value in the header or in the column it was given in, and a merged set does not name the sets it is made of.";
        "Says of each mapping what the header says of all, and lifts what every mapping says into the header.";
    InvertsSubclasses("Turning a mapping of `rdfs:subClassOf` round"): Convention, Sssom, UP_TO_1_6_1;
        "Turns it into one of `sssom:superClassOf`.";
        "Has no inverse for it.";
    OnlySuperclassesAreTurned("Mappings turned round in an ontology made of a set"): Convention, Sssom, UP_TO_1_6_1;
        "Turns those of `sssom:superClassOf` alone.";
        "Turns every mapping `sssom invert` turns.";
    ExtractedOrderOf1_6("The order `sssom parse` has the mappings of an ontology in, in ODK 1.6"): Convention, Sssom, &[V1_6];
        "Orders them by a hash over the 46 slots a mapping has there.";
        "Orders them by a hash over the 52 slots a mapping has in ODK 1.7.";
    ExtractedOrderOf1_6_1("The order `sssom parse` has the mappings of an ontology in, in ODK 1.6.1"): Convention, Sssom, &[V1_6_1];
        "Orders them by a hash over the 49 slots a mapping has there.";
        "Orders them by a hash over the 52 slots a mapping has in ODK 1.7.";

    // The rest.
    PermutationsAreIgnored("`permutations` in a pattern"): Fault(Loses), DosdpTools, UP_TO_1_6_1;
        "Reads them and makes no annotation of them.";
        "Makes the annotations they state.";
    DataVariablesAreTextOnly("Data variables in the logical text of a pattern"): Fault(Loses), DosdpTools, UP_TO_1_6_1;
        "Quotes the value of a data variable in logical text as if it were a name, and leaves the axiom out without a word.";
        "Fills it in as it is, and takes one that is an IRI for the value of an annotation.";
    LiteralsSayTheyAreStrings("Texts in an ontology made from a pattern"): Convention, DosdpTools, UP_TO_1_6_1;
        "Writes `^^xsd:string` behind each.";
        "Leaves the datatype out, as functional syntax may.";
    RelationsShareAnEdge("Several relations between the same two terms in `kgx transform`"): Fault(Loses), Kgx, EVERY;
        "Writes one edge for all that have one predicate, which is `biolink:related_to` for every relation the Biolink model does not have. It has the relation of the last.";
        "Writes an edge for each.";
    TextsLoseQuotes("A backslash and a quotation mark in a text, in `kgx transform`"): Fault(Loses), Kgx, EVERY;
        "Drops both wherever they stand together.";
        "Writes the text as it is.";
    EdgeAnnotationsAreRaw("Annotations of an edge in `kgx transform`"): Convention, Kgx, UP_TO_1_6_1;
        "Writes all of them in one cell, `meta`, as the graph has them.";
        "Writes a column for each.";
    KgxMapsOf1_6_1("The maps of KGX up to ODK 1.6.1"): Convention, Kgx, UP_TO_1_6_1;
        "Takes prefixes, predicates and categories from the maps of its version.";
        "Takes them from those of ODK 1.7, and a prefix from the longest namespace that fits.";
    SynonymColumnsInThePlural("The columns of synonyms in `kgx transform`"): Convention, Kgx, &[V1_6];
        "Names them `exact_synonyms`, `broad_synonyms` and so on, after the other columns.";
        "Names them `exact_synonym`, `broad_synonym` and so on, and has them lead.";
    NullWordsAreNoTranslation("The words `NA`, `None`, `null` and `nan` in a table of translations, in `babelon`"): Fault(Loses), Babelon, EVERY;
        "Reads a cell that holds one of 18 such words as an empty one, so that a label `None` loses its translation.";
        "Reads the word, but in a column that holds no free text, and as the translation of a row whose status is `NOT_TRANSLATED`.";
    IdenticalRowsStay("Rows that stand twice in `babelon merge`"): Convention, Babelon, &[V1_6];
        "Writes a row as often as its tables have it.";
        "Writes it once.";
    ObjectsAreCountedAsSubjects("How many terms the object of a relation is mapped to, in `runoak diff-via-mappings`"): Fault(Changes), Oak, &[V1_6, V1_7];
        "Says it of the object by the count of the terms the subject is mapped to, and of the first comparison of a relation not at all.";
        "Counts the terms the object is mapped to.";
    MappingsToIrisCountAsNone("The mappings `runoak statistics` counts by predicate"): Fault(Loses), Oak, &[V1_6, V1_7];
        "Counts those to a text alone, so a `skos:exactMatch` to a term counts as none.";
        "Counts those to a term as well.";
    StatisticsNameTheUser("The user in `runoak statistics`"): Convention, Oak, &[V1_6, V1_7];
        "Writes `acted_on_behalf_of: root`, the user of the ODK's image.";
        "Names no user, so the report is the same whoever runs it.";
    RelationGraphPassesOverLimits("What a range, an `only` or an at-most restriction leads to"): Fault(Loses), RelationGraph, &[V1_6];
        "Passes over the range of a property, and over an axiom with an `only` or an at-most restriction in it, so the relations that follow from them are missing.";
        "Reads them.";
    ArqOfJena4_9("The answers of `arq`"): Convention, Arq, UP_TO_1_6_1;
        "Orders rows that nothing sorts, and the subjects of a graph, by the hashes of Jena 4.9.0, and a token or a name as a string. A graph opens with `@prefix`, a count is `Count = 4` and an `ASK` answers `Ask => Yes`. A duration is not divided, and a date is added to a duration as a duration is to a date. `IRI()` gives nothing for `http:` without a host, and `STRLANG()` keeps a tag as it is written.";
        "Does as Jena 6.2.0, which ODK 1.7 has: it orders them by its hashes, a graph opens with `PREFIX`, a count is `4` and an `ASK` answers `yes`. A duration is divided, and is added to a date from the right alone. `IRI()` gives `http:`, and a tag is spelled as it usually is.";
    ArqMakesOtherTerms("Values `arq` makes that are none"): Fault(Invalid), Arq, EVERY;
        "`STRLANG()` writes any text as a language tag; a year and a duration give `\"2021\"^^xsd:dateTime`; `xsd:positiveInteger(false)` is `\"0\"^^xsd:positiveInteger`.";
        "Gives nothing.";
    ArqComputesOtherValues("Values `arq` gets wrong"): Fault(Changes), Arq, EVERY;
        "`xsd:boolean()` of `NaN` is true, `ROUND(1e300)` is 9.2E18, the greatest integer of 64 bits, and `SUBSTR(\"abc\", 0)` leaves the last character out.";
        "`NaN` is false, a number is rounded whatever its size, and a text goes to its end.";
    ArqRoundsInfinity("`ROUND()` of infinity in `arq`"): Fault(Changes), Arq, UP_TO_1_6_1;
        "Gives 9.2E18, and 0 for `NaN`.";
        "Gives infinity, and `NaN`.";
    ArqHasNoFlagX("The flag `x` of `REGEX()` and `REPLACE()` in `arq`"): Fault(Refuses), Arq, UP_TO_1_6_1;
        "Refuses the query.";
        "Leaves the blanks of the pattern out.";
    ArqReadsCommentsInAPattern("A `#` under the flag `x` in `arq`"): Fault(Changes), Arq, &[V1_7];
        "Takes a `#` in the pattern, and all that follows it, for a comment, and a blank between `[` and `]` for nothing.";
        "Looks for the `#`, and for the blank.";
    DigitsOfJava11("Numbers with a point that a tool in Java works out"): Convention, Java, UP_TO_1_6_1;
        "Prints a digit more than the number needs now and then, as Java 11 does: `9.2233720368547748E18`.";
        "Prints the fewest digits that read back as the number, as Java does from release 19 on: `9.223372036854775E18`.";
    TsvalidWritesToStdout("Where `tsvalid` writes what it finds"): Convention, Tsvalid, BEFORE_1_6;
        "Writes it to standard output.";
        "Writes it to standard error.";
    CapturesHaveTheRecipesEnvironment("The environment of a `$(shell …)`"): Convention, Make, &[V1_7];
        "Gives it that of the recipe: what the build exports and what the command line assigns.";
        "Gives it the environment the run was started with.";
    FoldersAreReadAgain("Files that appear while a build runs"): Convention, Make, &[V1_7];
        "Finds a file in a folder it has read already.";
        "Reads each folder once and goes by what it found there.";
    OverridesAreNotExported("`MAKEOVERRIDES` in the environment of a recipe"): Convention, Make, &[V1_7];
        "Leaves it out.";
        "Has it there.";
    FilesOnTheWayStay("A file on the way to others that was there before the run"): Convention, Make, &[V1_7];
        "Keeps it where the run did not make it.";
        "Removes it where the run came to it behind another file on the way.";
}
