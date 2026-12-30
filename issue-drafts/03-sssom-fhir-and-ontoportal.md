`om sssom convert` leaves fields out of its FHIR and OntoPortal files

## What happens

- `--output-format fhir_json` has no `identifier`, `name`, `status`, `experimental` or `copyright` of the set, no `display` where a term has no label, and does not say why a mapping was made (the `mapping_justification` extension). sssom writes all of them.
- `--output-format ontoportal_json` has no `date` of a mapping, where sssom writes it.

## What should happen

The files should have what sssom puts in them.

## Who is affected

Whoever publishes a mapping set to a FHIR server or to an OntoPortal site such as BioPortal. No repository is known to do it in its build.

Suggested priority: low

Compared with: the sssom of ODK 1.7 (`obolibrary/odkfull:v1.7`), one set of mappings in each format.
