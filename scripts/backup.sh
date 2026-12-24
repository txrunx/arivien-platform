#!/bin/sh
# Runs inside arivien-store:  now | loop | list | restore NAME
set -eu
backup() {
  name=$(date +%Y%m%d-%H%M%S) dir=/backup/.part
  rm -rf "$dir" && mkdir -p "$dir"
  for db in /data/arivien.db /raw/raw.db; do
    copy="$dir/$(basename "$db")"
    sqlite3 "$db" ".timeout 10000" ".backup '$copy'"
    [ "$(sqlite3 "$copy" 'PRAGMA integrity_check')" = ok ]
  done
  tar -C /site -czf "$dir/site.tar.gz" semantics policies configs site-docs
  tar -C /settings -czf "$dir/settings.tar.gz" .    # holds camera passwords: keep the backup safe
  mv "$dir" "/backup/$name"
  ls -d /backup/2* | sort -r | tail -n +$((${BACKUP_KEEP:-14} + 1)) | xargs -r rm -rf
  echo "backup $name"
}
case ${1:-now} in
  now) backup ;;
  list) ls /backup ;;
  loop) while :; do
      # Only when one is due: restarts must not push out the good old ones.
      if [ -z "$(find /backup -maxdepth 1 -name '2*' -mmin "-$((${BACKUP_EVERY_S:-86400} / 60))")" ]; then
        if sh "$0" now; then rm -f /backup/FAILED; else touch /backup/FAILED; echo "backup FAILED"; fi
      fi
      sleep 300
    done ;;
  restore)
    from="/backup/${2:?which backup? see: list}"
    for f in "$from/arivien.db" "$from/raw.db"; do [ "$(sqlite3 "$f" 'PRAGMA integrity_check')" = ok ]; done
    rm -f /data/arivien.db-* /raw/raw.db-*
    cp "$from/arivien.db" /data/arivien.db
    cp "$from/raw.db" /raw/raw.db
    if [ -e "$from/settings.tar.gz" ]; then tar -C /settings -xzf "$from/settings.tar.gz"; fi
    # The index is made from the events: throw it away, the indexer builds it again.
    rm -f /index/rag.db /index/rag.db-*
    echo "restored $2" ;;
esac
