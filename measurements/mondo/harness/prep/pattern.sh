# a new pattern and a new QC query, each in a folder the build takes every file of
sed -e 's/^pattern_name: poisoning/pattern_name: measured_poisoning/' -e 's#patterns/poisoning.yaml#patterns/measured_poisoning.yaml#' ../patterns/dosdp-patterns/poisoning.yaml > ../patterns/dosdp-patterns/measured_poisoning.yaml
sed -e 's/MONDO/MONDO/' ../sparql/qc/mondo/qc-check-for-two-replaced-by-annotations.sparql > ../sparql/qc/mondo/qc-measured.sparql
