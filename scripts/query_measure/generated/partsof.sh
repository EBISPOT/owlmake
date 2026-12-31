D=$1
docker run --rm -v "$PWD":/work -w /work obolibrary/odkfull:v1.7 java -cp /odk/tools/robot.jar Rows.java $D/*.rq > parts.log 2>&1; tail -2 parts.log | cut -c1-300
../ord2/om3 query -i d.ttl $(for f in $D/*.rq; do echo "--query-pair $f $f.om.tsv"; done) > parts.om.log 2>&1
for f in $D/*.rq; do [ "$(wc -l < $f.r1)" = 1 ] && : > $f.r1; cmp -s $f.r1 $f.om.tsv && echo "same $(tail -1 $f)" || echo "DIFF $f $(tail -1 $f)"; done
