#!/bin/bash
# omloop.sh: catchup.sh again and again while the reference is running, and once more when it has ended
cd /home/user/small-odk; while pgrep -f "^/bin/bash bin/(ref|queue|queue3|queue4|queue5|queue6).sh" >/dev/null; do bin/catchup.sh >> cu2.log 2>&1; sleep 20; done; bin/catchup.sh >> cu2.log 2>&1
