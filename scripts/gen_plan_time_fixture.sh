#!/usr/bin/env bash
# Record what GNU Make builds for the fixtures under tests/fixtures/plan-time.
#
#   scripts/gen_plan_time_fixture.sh [<name> ...]      (default: every fixture)
#
# With DRY_RUN_ONLY set it records what `make -n` says, and nothing else.
#
# A fixture is a directory holding
#
#   tree/        a repository whose build is a Makefile
#   world/       files laid over the tree AFTER a plan is written and BEFORE
#                the build: what changed in the meantime
#   targets      the targets to build, one a line (default: out.txt); an empty file for a
#                run that names none
#   unrelated    a target whose build must run nothing of the other recipes
#   plan-lists   the patterns a plan of the tree states, one a line: the pattern, then
#                ` without TEXT` for each text it leaves names out by
#   grown/       files that a pattern the plan states would name, or that a pattern rule
#                would make a file of the tree from: the plan stays as it was written, and a
#                build from it is given them
#   gone         files of the tree that a pattern the plan states names, one a line:
#                with them removed the plan stays as it was written, and a build from
#                it is given the files that are left
#   as-wildcard/Makefile, as-ls/Makefile
#                the tree's Makefile with its listing spelled the other way,
#                `$(wildcard PATTERN)` or `$(shell ls PATTERN)`: the same build
#   plan-holds   text the plan file must hold, one a line
#   build-says   text a build from the plan alone must say on stderr, one a line
#   no-build     the tree cannot be built here (it fetches); only its plan is held to the tests
#   robot        the build runs `robot`: GNU Make runs owlmake's ontology command under that
#                name (`$OM`, by default this checkout's target/debug/om), and the file says
#                why nothing the fixture records depends on which program extracted it
#   refused      text the refusal of the tree's plan must name; nothing is built
#   plan-args    what the plan is written under, one a line: `NAME=value` on the command
#                line, `env NAME=value` in the environment; the plan must be the one
#                written under none
#   build-args   what the build runs under, in the same form: GNU Make is given the same
#   refused-args `ARGS :: TEXT` a line: a build given ARGS (in that form, ` ; ` between
#                two) is refused, and the refusal names TEXT
#   dry-run-says what `om make -n <targets>` prints where it is another recipe than `make -n`
#                prints, with the reason on lines that open with `#`, and `{tree}` where it
#                names the directory it runs in
#
# and this script writes, from GNU Make run over copies of it,
#
#   expect/             every file `make <targets>` wrote in tree + world
#   expect-left         every file of tree + world that `make <targets>` leaves, one a line:
#                       a file the build removes is not among them
#   expect-unrelated/   every file `make <unrelated>` wrote in the tree
#   expect-grown/       every file `make <targets>` wrote in tree + grown
#   expect-gone/        every file `make <targets>` wrote in the tree without the files of `gone`
#   dry-run             what `make -n <targets>` says of tree + world: `exit STATUS`, then the
#                       lines it prints but for its own (`make[1]: …`), `{tree}` where it names
#                       the directory it runs in
#   dry-run-writes      the files `make -n <targets>` writes, one a line, but for `runs.txt` and
#                       `ran-in-*`: those a command writes that runs as the configuration is
#                       read. A fixture where it writes none has no such file
#   make-refused        for each line of `refused-args`, what GNU Make does given the same:
#                       its exit status and what it says
#   MAKE_VERSION        the Make that wrote them
#
# tests/plan_time.rs holds owlmake to those files: built from the plan alone,
# after the Makefile is gone and the world has changed.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
fixtures="$here/tests/fixtures/plan-time"
names=("$@")
if [ "${#names[@]}" -eq 0 ]; then
  for d in "$fixtures"/*/; do names+=("$(basename "$d")"); done
fi

# Copy into "$3" every file of "$2" that "$1" lacks or holds differently.
written() {
  local before="$1" after="$2" into="$3"
  (cd "$after" && find . -type f | sort) | while read -r f; do
    if ! cmp -s "$before/$f" "$after/$f"; then
      mkdir -p "$into/$(dirname "$f")"
      cp "$after/$f" "$into/$f"
    fi
  done
}

machines_path="$PATH"
for name in "${names[@]}"; do
  fixture="$fixtures/$name"
  [ -d "$fixture/tree" ] || { echo "no fixture $name" >&2; exit 1; }
  if [ -f "$fixture/refused" ] || [ -f "$fixture/no-build" ]; then
    echo "$name: nothing is built; nothing to record"
    continue
  fi
  work="$(mktemp -d)"

  # The ontology command a build runs as `robot` is owlmake's.
  PATH="$machines_path"
  if [ -f "$fixture/robot" ]; then
    om="${OM:-$here/target/debug/om}"
    [ -x "$om" ] || { echo "$name: GNU Make runs \`robot\` as $om, which is not built" >&2; exit 1; }
    mkdir -p "$work/robot"
    printf '#!/bin/sh\nexec "%s" "$@"\n' "$om" > "$work/robot/robot"
    chmod +x "$work/robot/robot"
    PATH="$work/robot:$machines_path"
  fi
  targets="out.txt"
  [ -f "$fixture/targets" ] && targets="$(tr '\n' ' ' < "$fixture/targets")"

  # What the build is run under: assignments on the command line, and in the
  # environment.
  args=(); envs=()
  if [ -f "$fixture/build-args" ]; then
    while IFS= read -r line; do
      [ -n "$line" ] || continue
      case "$line" in
        "env "*) envs+=("${line#env }") ;;
        *) args+=("$line") ;;
      esac
    done < "$fixture/build-args"
  fi

  cp -R "$fixture/tree" "$work/before"
  # What changes in the meantime is newer than the tree, in the copies as well.
  [ -d "$fixture/world" ] && sleep 0.05 && cp -R "$fixture/world/." "$work/before/"

  cp -Rp "$work/before" "$work/dry"
  status=0
  # shellcheck disable=SC2086
  said="$(cd "$work/dry" && env "${envs[@]}" make -n $targets "${args[@]}" 2>/dev/null)" || status=$?
  {
    echo "exit $status"
    printf '%s\n' "$said" | sed -e "s|$work/dry|{tree}|g" -e '/^make\(\[[0-9]*\]\)\{0,1\}: /d'
  } > "$fixture/dry-run"
  mkdir -p "$work/dry-expect"
  written "$work/before" "$work/dry" "$work/dry-expect"
  (cd "$work/dry-expect" && find . -type f | sed -e 's|^\./||' -e '/^ran-in-/d' -e '/^runs\.txt$/d' | LC_ALL=C sort) > "$work/dry-run-writes"
  if [ -s "$work/dry-run-writes" ]; then cp "$work/dry-run-writes" "$fixture/dry-run-writes"; fi
  if [ -n "${DRY_RUN_ONLY:-}" ]; then
    echo "$name: recorded what \`make -n\` says"
    continue
  fi

  cp -Rp "$work/before" "$work/after"
  # shellcheck disable=SC2086
  (cd "$work/after" && env "${envs[@]}" make -s $targets "${args[@]}")
  mkdir -p "$work/expect"
  written "$work/before" "$work/after" "$work/expect"
  if [ -d "$fixture/expect" ]; then mv "$fixture/expect" "$work/expect.was"; fi
  mv "$work/expect" "$fixture/expect"
  (cd "$work/after" && find . -type f | sed 's|^\./||' | LC_ALL=C sort) > "$fixture/expect-left"

  # The other spelling of a listing is the same build to GNU Make.
  for spelled in as-wildcard as-ls; do
    [ -f "$fixture/$spelled/Makefile" ] || continue
    cp -R "$work/before" "$work/$spelled-after"
    cp "$fixture/$spelled/Makefile" "$work/$spelled-after/Makefile"
    # shellcheck disable=SC2086
    (cd "$work/$spelled-after" && env "${envs[@]}" make -s $targets "${args[@]}" 2>/dev/null)
    (cd "$fixture/expect" && find . -type f | sort) | while read -r f; do
      cmp -s "$fixture/expect/$f" "$work/$spelled-after/$f" || {
        echo "$name: GNU Make builds $f differently from $spelled/Makefile" >&2; exit 1; }
    done
  done

  if [ -f "$fixture/unrelated" ]; then
    cp -R "$fixture/tree" "$work/u-before"
    cp -R "$fixture/tree" "$work/u-after"
    (cd "$work/u-after" && make -s "$(head -1 "$fixture/unrelated")")
    mkdir -p "$work/expect-unrelated"
    written "$work/u-before" "$work/u-after" "$work/expect-unrelated"
    if [ -d "$fixture/expect-unrelated" ]; then mv "$fixture/expect-unrelated" "$work/expect-unrelated.was"; fi
    mv "$work/expect-unrelated" "$fixture/expect-unrelated"
  fi
  # What GNU Make builds once a listing matches more files, or fewer.
  for change in grown gone; do
    [ -e "$fixture/$change" ] || continue
    cp -R "$fixture/tree" "$work/$change-before"
    if [ "$change" = grown ]; then
      cp -R "$fixture/grown/." "$work/$change-before/"
    else
      while read -r f; do [ -z "$f" ] || rm "$work/$change-before/$f"; done < "$fixture/gone"
    fi
    cp -R "$work/$change-before" "$work/$change-after"
    # shellcheck disable=SC2086
    (cd "$work/$change-after" && make -s $targets)
    mkdir -p "$work/expect-$change"
    written "$work/$change-before" "$work/$change-after" "$work/expect-$change"
    if [ -d "$fixture/expect-$change" ]; then mv "$fixture/expect-$change" "$work/expect-$change.was"; fi
    mv "$work/expect-$change" "$fixture/expect-$change"
  done
  if [ -f "$fixture/refused-args" ]; then
    : > "$fixture/make-refused"
    while IFS= read -r line; do
      [ -n "$line" ] || continue
      given="${line%% :: *}"
      rargs=(); renvs=()
      while IFS= read -r one; do
        case "$one" in
          "env "*) renvs+=("${one#env }") ;;
          *) rargs+=("$one") ;;
        esac
      done < <(printf '%s\n' "$given" | sed 's/ ; /\n/g')
      rm -rf "$work/refused"; cp -R "$work/before" "$work/refused"
      status=0
      # shellcheck disable=SC2086
      said="$(cd "$work/refused" && env "${renvs[@]}" make -s $targets "${rargs[@]}" 2>&1 >/dev/null)" || status=$?
      printf '%s :: exit %s :: %s\n' "$given" "$status" "$(printf '%s' "$said" | tr '\n' ' ')" >> "$fixture/make-refused"
    done < "$fixture/refused-args"
  fi
  make --version | sed -n 1p > "$fixture/MAKE_VERSION"
  echo "$name: recorded $(cd "$fixture/expect" && find . -type f | wc -l) file(s) from $(head -1 "$fixture/MAKE_VERSION")"
done
