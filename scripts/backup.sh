#!/bin/sh
# Runs inside arivien-store:  now | loop | list | restore NAME
set -eu
crypt=/usr/local/bin/arivien-normalizer    # knows AES, with the key from secrets/backup_key
# Backups of version 0.7 and before are readable for everybody who gets the disk.
seal_old() {
  for f in /backup/2*/*.db /backup/2*/*.tar.gz; do
    [ -e "$f" ] || continue
    "$crypt" --seal "$f" "$f.sealed" && rm -f "$f"
  done
}
backup() {
  name=$(date +%Y%m%d-%H%M%S) dir=/backup/.part
  rm -rf "$dir" && mkdir -p "$dir"
  for db in /data/arivien.db /raw/raw.db; do
    copy="$dir/$(basename "$db")"
    sqlite3 "$db" ".timeout 10000" ".backup '$copy'"
    [ "$(sqlite3 "$copy" 'PRAGMA integrity_check')" = ok ]
  done
  tar -C /site -czf "$dir/site.tar.gz" semantics policies configs site-docs
  tar -C /settings -czf "$dir/settings.tar.gz" .    # holds camera passwords
  for f in "$dir"/*; do "$crypt" --seal "$f" "$f.sealed" && rm -f "$f"; done
  # A backup that nobody can open is none.
  "$crypt" --open "$dir/arivien.db.sealed" /backup/.try; rm -f /backup/.try
  mv "$dir" "/backup/$name"
  ls -d /backup/2* | sort -r | tail -n +$((${BACKUP_KEEP:-14} + 1)) | xargs -r rm -rf
  echo "backup $name"
}
case ${1:-now} in
  now) backup ;;
  list) ls /backup ;;
  loop) rm -rf /backup/.open /backup/.try    # left by a restore that was cut off
    seal_old || echo "an old backup could not be encrypted"
    while :; do
      # Only when one is due: restarts must not push out the good old ones.
      if [ -z "$(find /backup -maxdepth 1 -name '2*' -mmin "-$((${BACKUP_EVERY_S:-86400} / 60))")" ]; then
        if sh "$0" now; then rm -f /backup/FAILED; else touch /backup/FAILED; echo "backup FAILED"; fi
      fi
      sleep 300
    done ;;
  restore)
    from="/backup/${2:?which backup? see: list}"
    [ -d "$from" ] || { echo "There is no backup $2"; exit 1; }
    if [ -e "$from/arivien.db.sealed" ]; then
      open=/backup/.open; rm -rf "$open"; mkdir "$open"; trap 'rm -rf /backup/.open' EXIT
      for f in "$from"/*.sealed; do "$crypt" --open "$f" "$open/$(basename "$f" .sealed)"; done
      from=$open
    fi
    for f in "$from/arivien.db" "$from/raw.db"; do [ "$(sqlite3 "$f" 'PRAGMA integrity_check')" = ok ]; done
    rm -f /data/arivien.db-* /raw/raw.db-*
    cp "$from/arivien.db" /data/arivien.db
    cp "$from/raw.db" /raw/raw.db
    if [ -e "$from/settings.tar.gz" ]; then tar -C /settings -xzf "$from/settings.tar.gz"; fi
    # The index is made from the events: throw it away, the indexer builds it again.
    rm -f /index/rag.db /index/rag.db-*
    echo "restored $2" ;;
esac
