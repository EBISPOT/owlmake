# In functional syntax, a heading can take another of a term's labels than ROBOT's when 25 or more ontologies are read

Suggested priority: low

Found while fixing #768. It is like #674, but a plain `merge` shows it, and ROBOT gives the same heading every time here.

## What happens

In functional syntax each term has a comment above it with its label, such as `# Annotation Property: … (has exact synonym)`. When several of the ontologies that were read give a term different labels, one of them is chosen. owlmake can choose another than ROBOT.

Only the comment differs. The axioms are the same.

It shows on the BioAssay ontology: in `merge -i bao_complete.owl`, the headings of `oboInOwl:hasExactSynonym` and `oboInOwl:inSubset` differ from ROBOT's, which were the same in 5 of 5 runs.

In the small case below there are 25 ontologies, and two of them label the term. Take out the one named `people` and the two tools agree. The same count showed when I cut the BioAssay files down: 25 were needed, and with any one of them gone the tools agreed. So the likely cause is the order of two ontologies that fall in one place of a table, after that table has grown. I have not shown that.

## What should happen

The label that ROBOT chooses, where ROBOT always chooses the same one.

## Who is affected

Anyone who compares functional-syntax files of an ontology with many imports against ROBOT's.

## How to reproduce

`make.sh`:

    b=http://www.bioassayontology.org/bao
    echo '<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">' > catalog-v001.xml
    file() { # name, label, imports…
        name=$1 label=$2; shift 2
        { echo "Ontology(<$b/$name.owl>"
          for i in "$@"; do echo "Import(<$b/$i.owl>)"; done
          if [ -n "$label" ]; then
              echo "Declaration(AnnotationProperty(<http://ex.org/p>))"
              echo "AnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#label> <http://ex.org/p> \"${label##*/}\")"
          fi
          echo ")"; } > "${name##*/}.ofn"
        echo "<uri name=\"$b/$name.owl\" uri=\"${name##*/}.ofn\"/>" >> catalog-v001.xml
    }
    vocabularies=$(printf 'bao_vocabulary_%s ' format instrument materialentity method organization people quality result role screenedentity software unit)
    terms=$(printf 'external/BAO_%s_import ' NCBITaxon NCIT CLO XX PATO EFO DOID CHEBI UBERON GO ERO)
    terms=${terms/BAO_XX/bao_UO}
    file bao_complete "" $vocabularies bao_external
    file bao_external "" $terms
    for v in $vocabularies; do file $v ""; done
    for t in $terms; do case $t in *NCIT*|*UO*) file $t $t;; *) file $t "";; esac; done
    echo '</catalog>' >> catalog-v001.xml

Then:

    bash make.sh
    om merge -i bao_complete.ofn -o merged.ofn

ROBOT 1.9.11 writes `# Annotation Property: <http://ex.org/p> (BAO_NCIT_import)` in 5 of 5 runs, and owlmake writes `(bao_UO_import)`.
