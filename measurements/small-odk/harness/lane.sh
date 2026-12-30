#!/bin/bash
# lane.sh PID CASES REPO...: once PID has ended, the reference for these cases of these repositories
cd /home/user/small-odk; while kill -0 $1 2>/dev/null; do sleep 3; done; export ONLY="$2"; shift 2; bin/ref.sh "$@"
