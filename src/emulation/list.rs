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
    OboRunsDefinitionsTogether("Several definitions of one class, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Writes the `intersection_of` lines of all of them in one frame, which read as one definition with every part of each. It does the same with several `union_of`.";
        "Writes one of them as lines and the others in `owl-axioms`.";
    OboGivesAnotherDefinitionsGenus("A definition OBO has no lines for, beside another of the class"): Fault(Changes), Robot, EVERY;
        "Writes the parts of it that have a line, such as its parent class, among the lines of the other definition.";
        "Writes it whole in `owl-axioms`, and nothing of it as a line.";
    OboRefusesInverses("A class or a range stated by the inverse of a relation, in an OBO file"): Fault(Refuses), Robot, EVERY;
        "Refuses the whole ontology for `SubClassOf(A inverse(R) some B)` and for the range of an inverse.";
        "Writes the statement in `owl-axioms`.";
    OboKeepsTwoOfSeveralRelations("Three or more relations that are equivalent or disjoint, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Writes the first and the last of them and loses the others. Of three or more disjoint classes it writes the first two as a line, beside all of them in `owl-axioms`.";
        "Writes the statement in `owl-axioms` alone.";
    OboLosesDomains("A domain that is no named class, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Leaves it out.";
        "Writes it in `owl-axioms`, as it does a range of that kind.";
    OboViewTakesEveryDefinition("Definitions beside `logical-definition-view-relation`, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Takes every definition for one by that relation: it leaves out one that is no `R some X`, and writes one by another relation without the relation, so that it reads as one by this.";
        "Writes the lines of a definition by that relation, and any other in `owl-axioms` as the two subclass axioms it is made of, which it reads as the definition.";
    OboIdsLoseTheAddress("Short names that stand for another address, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Writes `http://a.org/x#foo` and `http://b.org/y#foo` both as `foo`, one term with the parents of both, and `foo` reads as a name of the ontology's own. A class, a relation, a subset, a value and the ontology itself are named so.";
        "Writes a name the reader takes for the address, and the address in full where there is none.";
    OboShorthandLosesTheAddress("A relation known by its shorthand alone, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Writes `id: part_of` for a relation that states no cross-reference to its address, which the file then has nowhere.";
        "Names the relation by its address, and by the shorthand only where a cross-reference says what that stands for.";
    OboSeeAlsoIsAnotherProperty("`rdfs:seeAlso` in an OBO file"): Fault(Changes), Robot, EVERY;
        "Writes `seeAlso`, which reads as a property of the ontology's own or of oboInOwl.";
        "Writes `rdfs:seeAlso`.";
    OboTextEndsAtAnExclamationMark("An exclamation mark in a text, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Writes it as it is in a comment, a name and any other unquoted value, where it starts a remark: a reader drops the rest.";
        "Writes it as `\\!`.";
    OboLosesWhatHasNoFrame("What is said of a thing that has no frame, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Leaves out the annotations of data properties, datatypes, annotation properties, unnamed individuals and addresses that are no entity, their labels too.";
        "Writes them in `owl-axioms`.";
    OboLosesUnnamedValues("An annotation whose value is an unnamed individual, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Leaves it out.";
        "Writes it in `owl-axioms`.";
    OboLosesAnnotationsOfAnnotations("An annotation of an annotation of a statement, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Leaves it out.";
        "Writes the line, and the statement in full in `owl-axioms`, which owlmake reads in the place of what the line says.";
    OboLosesLanguages("The language of a text, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Writes the text of a name, a definition, a synonym or another value without its language.";
        "Writes the line, and the statement in full in `owl-axioms`, which owlmake reads in the place of what the line says.";
    OboAddressesBecomeTexts("A name or a synonym that is an address, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Writes the address as a text, and a text as an address where a line holds addresses.";
        "Writes the line, and the statement in full in `owl-axioms`, which owlmake reads in the place of what the line says.";
    OboDropsValues("Values a line cannot have, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Leaves out `owl:deprecated false`, a `date` that is none, an `oboInOwl:id` other than the frame's, the datatype of a value whose line is a text, a relation below `owl:topObjectProperty`, and one of two statements that come to one line.";
        "Writes `is_obsolete: false`, and the others in `owl-axioms`.";
    OboLosesDeclared("What is only declared, in an OBO file"): Fault(Loses), Robot, EVERY;
        "Leaves out a class, a relation or any other entity that nothing is said of.";
        "Writes a frame with its `id`, and in `owl-axioms` the declaration of what has no frame.";
    OboLinesBreak("Characters that break a line of an OBO file"): Fault(Invalid), Robot, EVERY;
        "Writes them as they are: the spaces of `replaced_by: General Research Use`, a quote or a brace in a cross-reference, a carriage return, the line break of a label in a remark that names a class, a brace in a text that `owltools` writes without quotes. No reader takes the file, ROBOT included.";
        "Escapes what OBO has an escape for, and writes a statement whose value is more than the word its line holds in `owl-axioms`. A carriage return, which OBO has no way to write, becomes a line break, with a warning.";
    OboEmptyDescriptionIsStated("A subset or a synonym type without a description, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Reads the empty description its line has to have, `subsetdef: slim \"\"`, as a comment or a label with no text.";
        "Reads it as no description.";
    OboRefusalLeavesAnEmptyFile("An ontology that cannot be written as OBO"): Fault(Invalid), Robot, EVERY;
        "Fails, for a class with two names for example, and leaves an empty file, which reads as an ontology that says nothing.";
        "Fails and leaves no file.";
    OboOnlyInAnAndIsSome("`only` inside an `and`, in an OBO file"): Fault(Changes), Robot, EVERY;
        "Writes `R some X and R only Y` as two plain lines, `relationship: R X` and `relationship: R Y`, and the second reads as `R some Y`.";
        "Writes a line for each part with what that part says, `relationship: R Y {all_only=\"true\"}` for the second.";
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
    XmlDeclaresAnyPrefix("Prefixes XML cannot declare, in RDF/XML"): Fault(Invalid), Robot, EVERY;
        "Declares every prefix of the ontology, also `1n` or an `xml` of another namespace, and no XML reader takes the file.";
        "Leaves such a prefix out, and makes another where a property needs one.";
    XmlHoldsAnyCharacter("Characters XML does not have, in RDF/XML and OWL/XML"): Fault(Invalid), Robot, EVERY;
        "Writes a control character of a text as it is, and no XML reader takes the file.";
        "Fails and names the character and where it stands, since no XML document can hold it.";
    QueryMakesAnyIri("`IRI()` of a text that is no IRI, in a query"): Fault(Invalid), Robot, EVERY;
        "Makes an IRI of any text, such as `http://ex/a b`, which no reader of the answer takes.";
        "Makes none, so the variable stays unbound, as SPARQL has it.";
    QueryTakesAnyLanguage("`STRLANG()` with a text that is no language tag, in a query"): Fault(Invalid), Robot, EVERY;
        "Writes the text as the tag, `\"a\"@x y`, which no reader of the answer takes.";
        "Gives nothing.";
    QueryComputesOtherValues("Values a query of ROBOT gets wrong"): Fault(Changes), Robot, EVERY;
        "`ROUND()` gives 9.2E18 for infinity and for any greater number, and 0 for `NaN`; `YEAR()` gives 44 for the year -44; `xsd:long(true)` is an `xsd:integer`; `SUBSTR(\"abc\", 0)` leaves the last character out.";
        "Gives the number rounded, the year with its sign, a value of the datatype that is asked for, and the text to its end.";
    QueryHasNoFlagX("The flag `x` of `REGEX()` and `REPLACE()` in a query"): Fault(Refuses), Robot, EVERY;
        "Refuses the query.";
        "Leaves the blanks of the pattern out.";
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
    SubsetsStateOtherRelations("How the classes of a subset are related, in `ontology-release-runner`"): Fault(Changes), Owltools, EVERY;
        "Leaves a class below nothing where the classes it is below are below each other, and writes `R some X` for `R only X` and for `R max 1 X`.";
        "Writes the class below each of them, `R only X` as it is, and nothing for `R max 1 X`, as `--extract-ontology-subset` does.";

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
    TurtleSaysNaN("A mapping with no confidence, in Turtle"): Fault(Changes), Sssom, &[V1_6_1];
        "Says that its confidence is `NaN` where another mapping of the set has one.";
        "Says nothing of it.";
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
    EdgeAnnotationsAreRaw("Annotations of an edge in `kgx transform`"): Convention, Kgx, UP_TO_1_6_1;
        "Writes all of them in one cell, `meta`, as the graph has them.";
        "Writes a column for each.";
    KgxMapsOf1_6_1("The maps of KGX up to ODK 1.6.1"): Convention, Kgx, UP_TO_1_6_1;
        "Takes prefixes, predicates and categories from the maps of its version.";
        "Takes them from those of ODK 1.7, and a prefix from the longest namespace that fits.";
    SynonymColumnsInThePlural("The columns of synonyms in `kgx transform`"): Convention, Kgx, &[V1_6];
        "Names them `exact_synonyms`, `broad_synonyms` and so on, after the other columns.";
        "Names them `exact_synonym`, `broad_synonym` and so on, and has them lead.";
    IdenticalRowsStay("Rows that stand twice in `babelon merge`"): Convention, Babelon, &[V1_6];
        "Writes a row as often as its tables have it.";
        "Writes it once.";
    RelationGraphPassesOverLimits("Relations in an ontology database"): Fault(Loses), SemanticSql, &[V1_6];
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
