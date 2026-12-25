#!/bin/sh
# Every place that carries the version says the same thing. With an argument (a tag such as v1.2.0 or v1.2.0-rc.1),
# that version is the one they must all say: v1.2.0-rc.1 releases the 1.2.0 code as a prerelease.
set -eu
cd "$(dirname "$0")/.."

first() { sed -n "$2" "$1" | head -1; }

want=${1:-}
want=${want#v}
want=${want%%-*}

found="Cargo.toml|$(first Cargo.toml 's/^version = "\(.*\)"$/\1/p')
app/src-tauri/Cargo.toml|$(first app/src-tauri/Cargo.toml 's/^version = "\(.*\)"$/\1/p')
app/src-tauri/tauri.conf.json|$(first app/src-tauri/tauri.conf.json 's/^ *"version": "\(.*\)",$/\1/p')
app/package.json|$(first app/package.json 's/^ *"version": "\(.*\)",$/\1/p')
macos/GuardianShield.xcodeproj/project.pbxproj|$(grep -o 'MARKETING_VERSION = [^;]*' macos/GuardianShield.xcodeproj/project.pbxproj | head -1 | sed 's/.*= //')"

ref=${want:-$(printf '%s\n' "$found" | head -1 | cut -d'|' -f2)}
bad=0
printf '%s\n' "$found" | while IFS='|' read -r file version; do
  if [ "$version" != "$ref" ]; then
    echo "::error file=$file::version is '$version', expected '$ref'"
    exit 1
  fi
done || bad=1
[ "$bad" = 0 ] || exit 1
echo "version $ref in every file"
