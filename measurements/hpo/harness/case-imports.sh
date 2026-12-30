#!/bin/bash
# case-imports.sh SIDE: terms added to three term files, then the merged import made again from the mirrors on disk
cd /home/user/measure; S=$1; T=hpo-$S-imports; [ $S = om ] && M='om make' || M=make
cases/hpo-import-terms.sh $T
./run.sh $S $T case.importterms.$S "$M no-mirror-refresh-merged"
