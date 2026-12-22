#!/bin/sh
# Creates the repository if it does not exist, then pushes main. Safe to run again.
#   GITHUB_USER=you REPO_NAME=arivien-platform VISIBILITY=private sh scripts/push-to-github.sh
set -eu
cd "$(dirname "$0")/.."
user=${GITHUB_USER:-$(gh api user -q .login)} name=${REPO_NAME:-arivien-platform} visibility=${VISIBILITY:-private}
case $visibility in private|public|internal) ;; *) echo "VISIBILITY must be private, public or internal"; exit 1 ;; esac
if git ls-files | grep -qE '^(secrets|certs)/|(^|/)\.env$|\.db$'; then echo "Secrets or data are in Git. Not pushed."; exit 1; fi
url="https://github.com/$user/$name.git"
if git remote get-url origin >/dev/null 2>&1; then
  [ "$(git remote get-url origin)" = "$url" ] || { echo "origin is another repository: $(git remote get-url origin)"; exit 1; }
elif gh repo view "$user/$name" >/dev/null 2>&1; then
  echo "$user/$name exists already and is not connected to this folder. Choose another REPO_NAME."; exit 1
else
  gh repo create "$user/$name" "--$visibility" --description "Local-first camera alerts: Frigate, fixed rules, bounded agent" >/dev/null
  git remote add origin "$url"
fi
git push -u origin main
gh repo view "$user/$name" --json url,visibility,defaultBranchRef
