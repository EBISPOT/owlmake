# ombare with the Python libraries of the ODK 1.6.1 image, which the repositories' own scripts import; none of its programs
FROM ombare
COPY --from=odk161ca /usr/local/lib/python3.12/dist-packages /usr/local/lib/python3.12/dist-packages
RUN python3 -c "import oaklib, pandas, rdflib, yaml, click, requests, curies" && ! which java make robot sssom sssom-cli odk-helper runoak semsql jq owltools
