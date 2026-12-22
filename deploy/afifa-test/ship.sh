#!/usr/bin/env bash
# AF-040: copies the practice site's files to a host and runs one afifa-test.sh command there.
#
#   deploy/afifa-test/ship.sh <ssh-host> [command]          files to /opt/afifa-test (PRACTICE_DIR), then the command
#   deploy/afifa-test/ship.sh local:<dir> [command]         the same into a folder on this machine (rehearsal)
#
# PRACTICE_DATA (default: the workspace folder practice-stack/, outside the public repository) holds the two files
# that are not in git: dataset.json (the invented people) and help-videos.json (the help-video catalogue).
# Files on the target that this never overwrites: .env, accounts.tsv, state/, web/ (made there).
set -euo pipefail
target="${1:?usage: ship.sh <ssh-host>|local:<dir> [command]}"; shift
here="$(cd "$(dirname "$0")" && pwd)"
data="${PRACTICE_DATA:-$here/../../../../practice-stack}"
[ -f "$data/dataset.json" ] && [ -f "$data/help-videos.json" ] || { echo "no dataset.json / help-videos.json in $data" >&2; exit 1; }
pack() {
  local tmp; tmp="$(mktemp -d)"
  tar -C "$here" -cf - --exclude=.env --exclude=accounts.tsv --exclude=state --exclude=web --exclude=web.new \
      --exclude='__pycache__' --exclude=site/start.html --exclude=ship.sh . | tar -C "$tmp" -xf -
  cp "$data/dataset.json" "$tmp/seed/dataset.json"
  mkdir -p "$tmp/state" && cp "$data/help-videos.json" "$tmp/state/help-videos.json"
  tar -C "$tmp" -czf - . ; rm -rf "$tmp"
}
case "$target" in
  local:*)
    dir="${target#local:}"; mkdir -p "$dir"
    pack | tar -C "$dir" -xzf -
    chmod +x "$dir/afifa-test.sh"
    if [ $# -gt 0 ]; then (cd "$dir" && ./afifa-test.sh "$@"); fi ;;
  *)
    dir="${PRACTICE_DIR:-/opt/afifa-test}"
    case "$dir" in */afifa-test) ;; *) echo "refused: PRACTICE_DIR must end in /afifa-test" >&2; exit 3 ;; esac
    pack | ssh -o BatchMode=yes "$target" "mkdir -p $dir && tar -C $dir --no-same-owner -xzf - && chmod 700 $dir && chmod +x $dir/afifa-test.sh && chmod 600 $dir/state/help-videos.json"
    if [ $# -gt 0 ]; then ssh -o BatchMode=yes "$target" "$dir/afifa-test.sh $*"; fi ;;
esac
