#!/usr/bin/env python3
"""Record which of the labels that several ontologies give a class ROBOT names it by.

    scripts/gen_opened_order_fixture.py graphs    write tests/fixtures/opened-order/graphs.txt
    scripts/gen_opened_order_fixture.py           write labels.robot.txt beside it

graphs.txt holds graphs of ontologies that import one another. A graph is its name on a
line, then a line for each ontology, the one that is converted first:

    IRI SYNTAX VERSION-IRI IMPORTS CLASSES

the imports as the numbers of their lines, counted from 0, in the order the document
names them, and the classes, C0 to C19, that the ontology labels with its number; `-`
stands for none. The first ontology gives all of the classes a comment. labels.robot.txt has a line for each graph: its
name, and the number each class is headed with in functional syntax, by class.

Needs docker, for the ROBOT 1.9.11 of the ODK image. A graph for which two runs of ROBOT
differ is an error. tests/cli.rs makes the same documents and holds `om convert` to the
labels.
"""
import os
import random
import re
import subprocess
import sys
import tempfile

IMAGE = os.environ.get("ODK_IMAGE", "obolibrary/odkfull:v1.7")
FIXTURES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../tests/fixtures/opened-order")
CLASSES = 20
BASE = "http://example.org/"
RDFS = "http://www.w3.org/2000/01/rdf-schema#"
OWL = "http://www.w3.org/2002/07/owl#"


def graph(name, size, syntaxes, chance):
    """A graph of `size` ontologies, by lines."""
    names = ["root"] + [chance.choice(["part/", "ext_", "import-"]) + f"{chance.randrange(10 ** chance.randint(1, 5))}.{i}" for i in range(1, size)]
    imports = [[] for _ in range(size)]
    for i in range(1, size):
        importers = {chance.randrange(min(i, 1 + 4 * chance.randint(0, 3)))}
        if chance.random() < 0.2:
            importers.add(chance.randrange(i))
        for importer in importers:
            imports[importer].append(i)
    # No program reads a Manchester document whose import is still being read.
    if "omn" not in syntaxes and chance.random() < 0.5:
        imports[-1].append(1)
    lines = [name]
    for i in range(size):
        chance.shuffle(imports[i])
        version = f"{BASE}{chance.randrange(1000)}/{names[i]}.owl" if chance.random() < 0.3 else "-"
        labelled = [c for c in range(CLASSES) if i and chance.random() < 0.15]
        listed = [",".join(map(str, numbers)) or "-" for numbers in (imports[i], labelled)]
        lines.append(" ".join([f"{BASE}{names[i]}.owl", chance.choice(syntaxes), version, *listed]))
    return lines


def bioassay():
    """Two labels among the imports of the BioAssay ontology."""
    base = "http://www.bioassayontology.org/bao/"
    vocabularies = "format instrument materialentity method organization people quality result role screenedentity software unit".split()
    terms = "NCBITaxon NCIT CLO UO PATO EFO DOID CHEBI UBERON GO ERO".split()
    iris = ["bao_complete", "bao_external", *(f"bao_vocabulary_{v}" for v in vocabularies)]
    iris += [f"external/{'bao' if t == 'UO' else 'BAO'}_{t}_import" for t in terms]
    lines = ["bioassay"]
    for i, iri in enumerate(iris):
        imports = {0: [*range(2, 14), 1], 1: range(14, 25)}.get(i, [])
        label = "0" if iri.endswith(("NCIT_import", "UO_import")) else "-"
        lines.append(f"{base}{iri}.owl ofn - {','.join(map(str, imports)) or '-'} {label}")
    return lines


def documents(lines, folder):
    """Write the documents of a graph, and the catalog that finds them."""
    rows = [line.split() for line in lines]
    catalog = ['<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">']
    for i, (iri, syntax, version, imports, labelled) in enumerate(rows):
        imports = [] if imports == "-" else [rows[int(n)][0] for n in imports.split(",")]
        labelled = set() if labelled == "-" else {int(n) for n in labelled.split(",")}
        classes = range(CLASSES) if i == 0 else sorted(labelled)
        out = []
        if syntax == "ofn":
            out.append(f"Ontology(<{iri}>{'' if version == '-' else f' <{version}>'}")
            out += [f"Import(<{imported}>)" for imported in imports]
            for c in classes:
                out.append(f"Declaration(Class(<{BASE}C{c}>))")
                if i == 0:
                    out.append(f'AnnotationAssertion(<{RDFS}comment> <{BASE}C{c}> "a class")')
                if c in labelled:
                    out.append(f'AnnotationAssertion(<{RDFS}label> <{BASE}C{c}> "{i}")')
            out.append(")")
        elif syntax == "omn":
            out += [f"Prefix: rdfs: <{RDFS}>", f"Ontology: <{iri}>{'' if version == '-' else f' <{version}>'}"]
            out += [f"Import: <{imported}>" for imported in imports] + ["AnnotationProperty: rdfs:label", "AnnotationProperty: rdfs:comment"]
            for c in classes:
                out.append(f"Class: <{BASE}C{c}>")
                if i == 0:
                    out.append('  Annotations: rdfs:comment "a class"')
                if c in labelled:
                    out.append(f'  Annotations: rdfs:label "{i}"')
        else:
            out += [f"<{iri}> a <{OWL}Ontology> ."]
            out += [] if version == "-" else [f"<{iri}> <{OWL}versionIRI> <{version}> ."]
            out += [f"<{iri}> <{OWL}imports> <{imported}> ." for imported in imports]
            for c in classes:
                out.append(f"<{BASE}C{c}> a <{OWL}Class> .")
                if i == 0:
                    out.append(f'<{BASE}C{c}> <{RDFS}comment> "a class" .')
                if c in labelled:
                    out.append(f'<{BASE}C{c}> <{RDFS}label> "{i}" .')
        with open(f"{folder}/{i}.{syntax}", "w") as f:
            f.write("\n".join(out) + "\n")
        catalog.append(f'<uri name="{iri}" uri="{i}.{syntax}"/>')
    with open(f"{folder}/catalog-v001.xml", "w") as f:
        f.write("\n".join(catalog + ["</catalog>"]) + "\n")


def graphs():
    with open(f"{FIXTURES}/graphs.txt") as f:
        blocks = f.read().strip().split("\n\n")
    return [(lines[0], lines[1:]) for lines in (block.split("\n") for block in blocks)]


def headings(path):
    with open(path) as f:
        found = dict(re.findall(r"^# Class: <.*/C(\d+)> \((\d+)\)$", f.read(), re.M))
    return " ".join(found.get(str(c), "-") for c in range(CLASSES))


def main():
    if sys.argv[1:] == ["graphs"]:
        chance = random.Random(814)
        kinds = [["ofn"], ["ttl"], ["omn"], ["ofn", "ttl", "omn"]]
        made = [bioassay()]
        made += [graph(f"{size}-{'-'.join(kind)}", size, kind, chance) for kind in kinds for size in (11, 12, 13, 24, 26, 50)]
        with open(f"{FIXTURES}/graphs.txt", "w") as f:
            f.write("\n\n".join("\n".join(lines) for lines in made) + "\n")
        return
    with tempfile.TemporaryDirectory() as work:
        for name, lines in graphs():
            os.mkdir(f"{work}/{name}")
            documents(lines, f"{work}/{name}")
        script = (
            "export JAVA_OPTS=-Xmx1G; one() { cd /work/$1; for run in 1 2; do robot convert -i 0.* -o robot.$run.ofn; done; }; "
            "export -f one; cd /work; ls | xargs -P 3 -I{} bash -c 'one {}'"
        )
        subprocess.run(["docker", "run", "--rm", "-v", f"{work}:/work", IMAGE, "bash", "-c", script], check=True)
        with open(f"{FIXTURES}/labels.robot.txt", "w") as f:
            for name, _ in graphs():
                first, second = (headings(f"{work}/{name}/robot.{run}.ofn") for run in (1, 2))
                if first != second:
                    sys.exit(f"{name}: two runs of ROBOT differ")
                f.write(f"{name} {first}\n")


if __name__ == "__main__":
    main()
