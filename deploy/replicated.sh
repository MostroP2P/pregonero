#!/bin/sh
#
# Runs pregonero with its database replicated to object storage.
#
# App Platform gives every container a clean filesystem, so without this the linked
# channels, nodes and relays would be forgotten on every deploy and restart. litestream
# restores the database before pregonero starts and streams every write out after.
#
# With no LITESTREAM_BUCKET it runs pregonero unchanged, so `docker run` and compose
# keep working with a plain volume.
#
# One writer only: keep instance_count at 1 and give any other deployment its own
# LITESTREAM_PATH, or two containers would corrupt the same replica.

set -eu

: "${PREGONERO_DB:=/data/pregonero.db}"
export PREGONERO_DB

if [ -z "${LITESTREAM_BUCKET:-}" ]; then
    echo "pregonero-replicated: LITESTREAM_BUCKET is unset, running without replication" >&2
    exec pregonero "$@"
fi

: "${LITESTREAM_PATH:=pregonero}"
: "${LITESTREAM_REGION:=nyc3}"
: "${LITESTREAM_ENDPOINT:=${LITESTREAM_REGION}.digitaloceanspaces.com}"
export LITESTREAM_PATH LITESTREAM_REGION LITESTREAM_ENDPOINT

echo "pregonero-replicated: restoring ${PREGONERO_DB} from s3://${LITESTREAM_BUCKET}/${LITESTREAM_PATH}" >&2
litestream restore -if-db-not-exists -if-replica-exists "$PREGONERO_DB"

# -exec hands one string to a shell: quote each argument so none is split or expanded.
command="pregonero"
for arg in "$@"; do
    command="$command '$(printf '%s' "$arg" | sed "s/'/'\\\\''/g")'"
done

# litestream supervises pregonero: it forwards SIGTERM and flushes the last pages to the
# bucket before exiting with pregonero.
exec litestream replicate -exec "$command"
