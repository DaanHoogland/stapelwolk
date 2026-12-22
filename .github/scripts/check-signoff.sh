#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Checks that every non-merge commit in BASE..HEAD carries a Developer Certificate of Origin
# sign-off by its author: a line "Signed-off-by: Name <author email>".
#
# Usage: check-signoff.sh <base> <head>
# A missing or all-zero base (a new branch) checks every commit reachable from head.
# Commits up to and including the last one before the sign-off rule (ADR 0007) are exempt.

set -euo pipefail

# The last commit made before sign-offs were required.
EXEMPT_UPTO=7fa89b5

base=${1:-}
head=${2:?usage: check-signoff.sh <base> <head>}

range=("$head" "^$EXEMPT_UPTO")
if [[ -n "$base" && ! "$base" =~ ^0+$ ]]; then
  range+=("^$base")
fi

failed=0
while read -r sha; do
  email=$(git log -1 --format='%ae' "$sha")
  if ! git log -1 --format='%(trailers:key=Signed-off-by,valueonly)' "$sha" \
      | grep -qiF "<$email>"; then
    echo "::error::$(git log -1 --format='%h %s' "$sha"): no Signed-off-by for <$email>"
    failed=1
  fi
done < <(git rev-list --no-merges "${range[@]}")

if [[ $failed -ne 0 ]]; then
  echo "Sign off each commit with 'git commit -s' (see CONTRIBUTING.md)."
  exit 1
fi
echo "All commits are signed off."
