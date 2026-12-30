#!/bin/bash
# cmploop.sh: cmp.sh every three minutes while runs go on
cd /home/user/small-odk; while pgrep -f "^/bin/bash bin/(omloop|catchup|queue5|queue6).sh" >/dev/null; do bin/cmp.sh >> cmp.log 2>&1; sleep 180; done; bin/cmp.sh >> cmp.log 2>&1; echo END >> cmp.log
