#!/bin/bash
# puts the next binary (nextom.sh) and the plan files it wrote in place; run between two cases of owlmake's
M=/home/user/mondo; grep -q '^ready' $M/next/out || { echo "the next binary is not ready"; exit 1; }
cp $M/next/om $M/bin/om.new && mv $M/bin/om.new $M/bin/om; sed "s#/next/#/bin/#" $M/next/om.sha > $M/bin/om.sha; cp $M/next/om.commit $M/bin/om.commit
(cd $M/next/plans && find . -name owlmake.yaml | while read -r f; do cp $f $M/base/om/$f; done)
cd $M/base/om && git add -A . && git -c user.name=x -c user.email=x@example.org commit -q --amend --no-edit
find . -iname '*makefile*' -not -path '*/.git/*' | head; echo "$(date +%T) om is $(cut -c1-8 $M/bin/om.commit) ($(cut -c1-12 $M/bin/om.sha))" | tee -a $M/tools/om-heavy.log
