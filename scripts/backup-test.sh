#!/bin/sh
# Makes a backup, looks whether anybody could read it, and puts it back. Services stop for a
# moment: not for a site that is in use. Takes about a minute.
set -eu
cd "$(dirname "$0")/.."
core="docker compose --profile core"
in_store() { $core exec -T arivien-store "$@" </dev/null; }
crypt=/usr/local/bin/arivien-normalizer
pass() { echo "PASS  $1"; }
expect() { [ "$2" = "$3" ] && pass "$1" || { echo "FAIL  $1: got '$2', expected '$3'"; exit 1; }; }

name=$(in_store sh /scripts/backup.sh now | sed -n 's/^backup //p')
[ -n "$name" ] || { echo "FAIL  no backup was made"; exit 1; }
clean() { in_store sh -c "rm -rf /backup/$name /tmp/other /tmp/x"; }
trap clean EXIT
expect "a backup has four files" "$(in_store ls "/backup/$name" | tr '\n' ' ')" "arivien.db.sealed raw.db.sealed settings.tar.gz.sealed site.tar.gz.sealed "
expect "all are encrypted" "$(in_store sh -c "for f in /backup/$name/*; do head -c 8 \$f; echo; done | sort -u")" ARVSEAL1
expect "no older backup is readable either" "$(in_store sh -c 'ls -d /backup/2*/* | grep -v "\.sealed$"' || true)" ""
if in_store sh -c "head -c 64 /dev/zero | tr '\0' a > /tmp/other; BACKUP_KEY_FILE=/tmp/other $crypt --open /backup/$name/arivien.db.sealed /tmp/x" 2>/dev/null; then echo "FAIL  another key opens it"; exit 1; fi
pass "another key does not open it"
if $core run --rm -T --no-deps arivien-store sh /scripts/backup.sh restore 20000101-000000 </dev/null >/dev/null 2>&1; then echo "FAIL  a backup that is not there was restored"; exit 1; fi
pass "a backup that is not there is refused"

events() { in_store sqlite3 /data/arivien.db ".timeout 5000" 'SELECT COUNT(*) FROM events'; }
before=$(events)
in_store sqlite3 /data/arivien.db ".timeout 5000" "CREATE TABLE IF NOT EXISTS backup_test(x)"    # comes after the backup
make --no-print-directory restore FROM="$name" >/dev/null 2>&1 || { echo "FAIL  the restore failed"; exit 1; }
for _ in $(seq 1 30); do [ -n "$(in_store true 2>&1)" ] || break; sleep 1; done
expect "what came after the backup is gone" "$(in_store sqlite3 /data/arivien.db ".timeout 5000" "SELECT COUNT(*) FROM sqlite_master WHERE name='backup_test'")" 0
[ "$(events)" -ge "$before" ] || { echo "FAIL  events are missing: $(events) of $before"; exit 1; }
pass "all $before events are back"
expect "nothing readable is left behind" "$(in_store ls -A /backup | grep '^\.' || true)" ""
echo "BACKUP TEST PASSED"
