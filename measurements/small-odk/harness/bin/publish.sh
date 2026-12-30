#!/bin/bash
# publish.sh: the harness and the tables, copied to measurements/small-odk of the checkout
W=/home/user/small-odk; D=/home/user/owlmake/measurements/small-odk; cd $W
mkdir -p $D/harness/{bin,img,proxy} $D/results
cp bin/{run.sh,ref.sh,om.sh,prist.sh,prep.sh,catchup.sh,again.sh,snap.py,compare.py,why.py,refs.py,table.py,slim.py,survey.py,script_imports.py} $D/harness/bin/
cp clone.sh list.py lines.py lane.sh $D/harness/; cp proxy/{start.sh,cache_addon.py} $D/harness/proxy/
for i in odk16 odk161 odk17 om ompy; do mkdir -p $D/harness/img/$i; cp img/$i/Dockerfile $D/harness/img/$i/; done
cp survey.tsv $D/results/survey.tsv; cp lines.tsv $D/results/lines.tsv
awk '{print $1"\t"$2}' clone.log | grep / > $D/results/commits.tsv
python3 -I bin/table.py $D/results > table.md 2> look.txt
grep -rlE "BEGIN CERT|BEGIN .*PRIVATE|gh[pousr]_[A-Za-z0-9]|@ebi|x-access-token" $D; du -sh $D; find $D -type f | wc -l
