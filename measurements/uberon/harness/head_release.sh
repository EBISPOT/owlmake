W=/home/user/uberon-work; export OM_BIN=$W/om/om-44036483
until [ -f $W/odk_last.done ]; do sleep 5; done
rm -rf "$W/plan-last"; cp -a $W/pristine $W/plan-last; (cd $W/plan-last/src/ontology && $OM_BIN make --regenerate --plan-only > /dev/null 2> $W/results/plan-last.err)
cmp $W/plan-last/owlmake.yaml $W/pristine-om/owlmake.yaml && cp $W/plan-last/src/ontology/diffs/owlmake.yaml $W/pristine-om/src/ontology/diffs/owlmake.yaml || exit 1
rm -rf "$W/plan-last"
for x in before after log meta binary; do mv $W/results/release.om.$x $W/results/release2.om.$x; done
$W/bin/run_line.sh om release "om make uberon DEPLOY_GH=false"
echo done > $W/head_release.done
