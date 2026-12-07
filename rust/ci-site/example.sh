#!/usr/bin/env bash
# Puts an example of a rotation of who is on-call into <site>, if it has none, as the bucket may
# not: one which started a few weeks ago, with an override next week, so that the page of it
# can be looked at.
#
#   example.sh <site>

set -euo pipefail

site="$1"
rotation="${site}/oncall/rotation.json"
if [[ -e "$rotation" ]]; then
    exit 0
fi
mkdir -p "$(dirname "$rotation")"
# The Sunday of this week, in UTC, as the rotation's weeks are from one.
sunday=$(date -u -d "-$(date -u +%w) days" +%F)
jq -n \
   --arg start "$(date -u -d "${sunday} -21 days" +%F)" \
   --arg updated "$(date -u +%F)" \
   --arg override "$(date -u -d "${sunday} +9 days" +%F)" \
   '{start_date: $start,
     updated: $updated,
     rotation: ["ann", "bob", "cat", "dan", "eve"],
     overrides: [{start_date: $override, duration_days: 3, oncall: "ann", reason: "An example of an override"}],
     source: "https://github.com/envoyproxy/envoy"}' \
   > "$rotation"
echo "There is no rotation, so an example of one is used:"
cat "$rotation"
