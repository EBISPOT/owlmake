#!/bin/bash
# queue3.sh: what queue.sh left out for want of disk, once that has ended
cd /home/user/small-odk; while pgrep -f "^/bin/bash bin/queue.sh" >/dev/null; do sleep 10; done
bin/ref.sh bio-attribute-ontology zebrafish-phenotype-ontology cell-ontology; ONLY="definitions patternised imports" bin/ref.sh fypo mammalian-phenotype-ontology pato
