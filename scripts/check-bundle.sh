#!/bin/zsh
# What macOS checks when it accepts the app and its network extension, checked before anyone downloads it. Works on the
# unsigned bundle of CI (the signature parts are skipped) and on the signed one of the release.
#   scripts/check-bundle.sh "target/Guardian Shield.app"
# Every one of these has gone wrong before, and none of them shows up in a build: macOS refuses the extension only on
# the Mac that installs it ("extension category returned error").
set -eu
setopt null_glob
cd "${0:h}/.."
app=${1:?usage: check-bundle.sh <Guardian Shield.app>}
ext=("$app"/Contents/Library/SystemExtensions/*.systemextension)
(( $#ext == 1 )) || { print -u2 "expected one system extension in $app, found $#ext"; exit 1 }
ext=$ext[1]
team=6H5PB3KS9X
fail=0
bad() { print -u2 "::error::$*"; fail=1 }
get() { plutil -extract "$2" raw -o - "$1" 2>/dev/null || true }

# 1. Nothing is left of the build's placeholders, such as $(TeamIdentifierPrefix), which Xcode fills in only when it signs.
for p in "$app/Contents/Info.plist" "$ext/Contents/Info.plist"; do
  grep -aq '\$(' "$p" && bad "$p still has a build placeholder: $(grep -a -o '[^>]*\$([^<]*' "$p" | head -1)"
done

# 2. The app and its extension are one version, one build. macOS replaces an installed extension only for a higher
#    build number, and the service turns away an app below the one in crates/guardiand/src/peer.rs.
minimum=$(sed -n 's/.*CFBundleVersion\] >= \\"\([0-9]*\)\\".*/\1/p' crates/guardiand/src/peer.rs)
for key in CFBundleShortVersionString CFBundleVersion; do
  a=$(get "$app/Contents/Info.plist" $key); e=$(get "$ext/Contents/Info.plist" $key)
  [[ -n $a && $a == $e ]] || bad "$key is '$a' in the app and '$e' in the extension"
done
build=$(get "$ext/Contents/Info.plist" CFBundleVersion)
[[ $build == <-> ]] && (( build >= minimum )) || bad "the build number '$build' is below $minimum (crates/guardiand/src/peer.rs)"

# 3. The Mach service of the extension starts with the team, and with one of the app groups it is signed with.
service=$(get "$ext/Contents/Info.plist" NetworkExtension.NEMachServiceName)
[[ $service == $team.* ]] || bad "NEMachServiceName is '$service', it must start with $team."

# 4. The provider class that Info.plist names is in the executable.
provider=$(get "$ext/Contents/Info.plist" 'NetworkExtension.NEProviderClasses.com\.apple\.networkextension\.app-proxy')
[[ -n $provider ]] || bad "the extension names no app proxy provider"
class=${provider#*.}
strings -a "$ext"/Contents/MacOS/* | grep -q "${#class}$class" || bad "the provider class $provider is not in the extension"

# 5. Signed: hardened runtime everywhere, entitlements that the profiles allow, groups that carry the service name.
# (Xcode signs ad hoc even when told not to: that has no team.)
if codesign -dvv "$ext" 2>&1 | grep -q "^TeamIdentifier=$team"; then
  for f in "$app" "$ext" "$app"/Contents/MacOS/*; do
    codesign -dvv "$f" 2>&1 | grep -q 'flags=.*runtime' || bad "$f is not signed with the hardened runtime"
    codesign -dvv "$f" 2>&1 | grep -q "TeamIdentifier=$team" || bad "$f is not signed by team $team"
  done
  codesign --verify --deep --strict "$app" 2>/dev/null || bad "the signature of $app does not verify"
  rights=$(mktemp); profile=$(mktemp); trap 'rm -f $rights $profile' EXIT
  codesign -d --entitlements - --xml "$ext" 2>/dev/null > $rights
  groups=(); i=0
  while g=$(plutil -extract "com\.apple\.security\.application-groups.$i" raw -o - $rights 2>/dev/null); do groups+=$g; (( ++i )); done
  ok=0; for g in $groups; do [[ $service == $g.* ]] && ok=1; done
  (( ok )) || bad "NEMachServiceName '$service' does not start with an app group of the extension: ${groups:-none}"
  for t in "$app" "$ext"; do
    security cms -D -i "$t/Contents/embedded.provisionprofile" 2>/dev/null > $profile || { bad "$t has no provisioning profile"; continue }
    codesign -d --entitlements - --xml "$t" 2>/dev/null > $rights
    # The keys of the entitlements, except the groups of the team: macOS lets a team's own groups through.
    for key in $(plutil -convert json -o - $rights | tr ',' '\n' | sed -n 's/^[{ ]*"\([^"]*\)":.*/\1/p'); do
      [[ $key == com.apple.security.application-groups ]] && continue
      plutil -extract "Entitlements.${key//./\\.}" raw -o - $profile >/dev/null 2>&1 || bad "$t claims $key, which its provisioning profile does not allow"
    done
  done
else
  echo "not signed: signature checks skipped"
fi
(( fail == 0 )) && echo "bundle ok: $(get "$app/Contents/Info.plist" CFBundleShortVersionString) ($build)"
exit $fail
