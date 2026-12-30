#!/bin/bash
# clone.sh: a shallow clone of each repository of repos.tsv, one after the other
cd /home/user/small-odk/clones
while IFS=$'\t' read -r repo odk ids; do
  d=${repo##*/}; [ -e $d/.git/index ] && continue
  [ -n "$(find . -maxdepth 1 -name '*:*')" ] && { echo "colon entry"; exit 1; }
  GIT_LFS_SKIP_SMUDGE=1 git clone -q --depth 1 https://github.com/$repo $d </dev/null || { sleep 6; GIT_LFS_SKIP_SMUDGE=1 git clone -q --depth 1 https://github.com/$repo $d </dev/null || echo "FAILED $repo"; }
  echo "$repo $(git -C $d rev-parse HEAD) $(du -sm $d | cut -f1)M"
done < ../repos.tsv
echo done
