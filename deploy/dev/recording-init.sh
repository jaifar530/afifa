#!/usr/bin/env bash
# AF-007/008, local development: writes the recording keys into .env.recording
# at the repository root (git ignores it). Garage reads the GARAGE_* values at
# start and creates the bucket and the access key from them; the backend reads
# S3_ACCESS_KEY_ID and S3_SECRET_ACCESS_KEY (the same key).
#
#   deploy/dev/recording-init.sh
#   docker compose -f docker-compose.dev.yml up -d
#
# Idempotent: keys already in the file are kept (Garage keeps the first key it
# was given in its volume). Values are random and never printed.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
file="${1:-$root/.env.recording}"
umask 077
touch "$file"
chmod 600 "$file" 2>/dev/null || true

hex() { od -An -tx1 -N"$1" /dev/urandom | tr -d ' \n'; }
value_of() { grep -E "^$1=" "$file" | tail -1 | cut -d= -f2- || true; }
added=()
put() {
  if [ -z "$(value_of "$1")" ]; then
    sed -i "/^$1=/d" "$file"
    printf '%s=%s\n' "$1" "$2" >> "$file"
    added+=("$1")
  fi
}

# One access key, under its Garage name and its S3 name.
access="$(value_of GARAGE_DEFAULT_ACCESS_KEY)"; access="${access:-$(value_of S3_ACCESS_KEY_ID)}"
access="${access:-GK$(hex 12)}"
secret="$(value_of GARAGE_DEFAULT_SECRET_KEY)"; secret="${secret:-$(value_of S3_SECRET_ACCESS_KEY)}"
secret="${secret:-$(hex 32)}"

put GARAGE_RPC_SECRET "$(hex 32)"
put GARAGE_ADMIN_TOKEN "$(hex 32)"
put GARAGE_DEFAULT_ACCESS_KEY "$access"
put GARAGE_DEFAULT_SECRET_KEY "$secret"
put GARAGE_DEFAULT_BUCKET afifa-recordings
put S3_ACCESS_KEY_ID "$access"
put S3_SECRET_ACCESS_KEY "$secret"
put S3_BUCKET afifa-recordings

if [ "${#added[@]}" -eq 0 ]; then
  echo "$file: all recording keys present, nothing changed"
else
  echo "$file: added ${added[*]} (values not shown)"
fi
