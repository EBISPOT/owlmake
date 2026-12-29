# the `robot` lines of UBERON's workflows, each way over the same inputs: robot_lines.sh SIDE
W=/home/user/uberon-work; SIDE=$1; R=$W/robotlines; B=/home/user/uberon-work/om/om-345010ed
run() { # NAME LINE
  mkdir -p $R/$SIDE/$1; chmod 777 $R/$SIDE/$1; T0=$(date +%s)
  if [ $SIDE = odk ]; then docker run --rm -e JAVA_OPTS=-Xmx6G -v $R/in:/in:ro -v $R/$SIDE/$1:/out -w /out odk17ca bash -c "$2" > $R/$SIDE.$1.log 2>&1
  else docker run --rm -v $B:/usr/local/bin/om:ro -v $R/in:/in:ro -v $R/$SIDE/$1:/out -w /out ombare bash -c "ln -s /usr/local/bin/om /usr/local/bin/robot; ${2//robot diff/om robot diff}" > $R/$SIDE.$1.log 2>&1; fi
  echo "$SIDE $1 exit $? $(( $(date +%s)-T0 )) s" >> $R/times; }
run edit "robot diff --labels True --left /in/base/src/ontology/uberon-edit.obo --left-catalog /in/base/src/ontology/catalog-v001.xml --right /in/head/src/ontology/uberon-edit.obo --right-catalog /in/head/src/ontology/catalog-v001.xml -f markdown -o edit-diff.md"
run base "robot diff --labels True --left /in/base/uberon-base.owl --left-catalog /in/base/src/ontology/catalog-v001.xml --right /in/head/uberon-base.owl --right-catalog /in/head/src/ontology/catalog-v001.xml -f markdown -o classification-diff.md"
run human "robot diff --left /in/base/human-view.owl --right /in/head/human-view.owl -f markdown -o human-report.md"
run mouse "robot diff --left /in/base/mouse-view.owl --right /in/head/mouse-view.owl -f markdown -o mouse-report.md"
[ -f $R/$SIDE/unsat/taxon-unsats.md ] || run unsat "robot explain -i /in/unsat.owl -M unsatisfiability -u all -r ELK -e taxon-unsats.md"
