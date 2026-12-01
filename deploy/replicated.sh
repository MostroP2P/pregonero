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
# LITESTREAM_PATH, or two containers would corrupt the same replica. Deploy overlap is
# handled by the handoff wait below.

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

# Handoff. On a redeploy App Platform starts this container while the previous one is
# still running, and stops the old one only once this one is up. Restoring right away
# would read the replica before the old container's final writes reach it, and the two
# would then replicate into the same path at once, which can corrupt it. Waiting first
# lets the old container receive SIGTERM and flush, so the restore sees its last write
# and only one writer is ever active. It also keeps two bots from competing for
# Telegram's getUpdates. A mitigation of the platform's overlap, not a lock: the
# platform does not offer one.
: "${LITESTREAM_HANDOFF_SECS:=60}"
case "$LITESTREAM_HANDOFF_SECS" in
    '' | *[!0-9]*)
        echo "pregonero-replicated: LITESTREAM_HANDOFF_SECS is '${LITESTREAM_HANDOFF_SECS}', not a whole number of seconds" >&2
        exit 1
        ;;
esac
if [ "$LITESTREAM_HANDOFF_SECS" -gt 0 ]; then
    echo "pregonero-replicated: waiting ${LITESTREAM_HANDOFF_SECS}s for the previous container to stop and flush" >&2
    sleep "$LITESTREAM_HANDOFF_SECS"
fi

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
