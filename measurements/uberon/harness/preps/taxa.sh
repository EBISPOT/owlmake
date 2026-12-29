cat >> src/ontology/config/taxa.yaml <<'Y'
  - taxon_id: NCBITaxon:7955000
    label: made-up fish
    bridging:
      - prefix: AmexDv
        name: sslso
Y
tail -6 src/ontology/config/taxa.yaml
