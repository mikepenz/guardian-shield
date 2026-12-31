#!/bin/zsh
# Builds "Guardian Shield.app" into target/: windows, app, network extension, service and command line tool, all signed.
# Usage: scripts/bundle.sh [--fast] [--unsigned] [--skip-frontend]
#   --fast           keeps the last build of the network extension if its files did not change.
#   --unsigned       builds everything but signs nothing and needs no Apple account. The release workflow signs the
#                    result in a separate job that runs none of this code (see docs/releasing.md).
#   --skip-frontend  does not build the windows; the caller has put them in app/dist already.
set -e
fast=0 unsigned=0 frontend=1
for arg in "$@"; do
  case $arg in
    --fast) fast=1 ;;
    --unsigned) unsigned=1 ;;
    --skip-frontend) frontend=0 ;;
    *) print -u2 "unknown option $arg"; exit 2 ;;
  esac
done
cd "${0:h}/.."
IDENTITY=${IDENTITY:-"Apple Development"}
APP=${APP:-"target/Guardian Shield.app"}
XC=${XC:-macos/build}
TEAM=6H5PB3KS9X

# The service accepts the app only if its build number is not below the one in crates/guardiand/src/peer.rs. The number
# is the time of the build, year to minute. A small number (a counter, say) makes the service turn the app away.
build=${BUILD_NUMBER:-$(date -u +%Y%m%d%H%M)}
minimum=$(sed -n 's/.*CFBundleVersion\] >= \\"\([0-9]*\)\\".*/\1/p' crates/guardiand/src/peer.rs)
[[ $minimum == <-> && $build == <-> ]] && (( build >= minimum )) || { print -u2 "build number $build is below $minimum, the lowest the service accepts (crates/guardiand/src/peer.rs)"; exit 1 }

# The windows. Packages install and build in a container, never on this Mac.
if (( frontend )); then
  container=(container); [[ -x /Library/GuardianShield/bin/guardian ]] && container=(/Library/GuardianShield/bin/guardian container)
  (cd app && $container run --rm -v "$PWD":/work -w /work docker.io/library/node:lts sh -c '{ [ -d node_modules ] || npm ci --ignore-scripts; } && npm run build')
fi
[[ -f app/dist/index.html ]] || { print -u2 "app/dist is missing: the windows were not built"; exit 1; }

built=$XC/built
if (( ! fast )) || [[ ! -e $built ]] || [[ -n $(find macos -path macos/build -prune -o -path '*/xcuserdata' -prune -o -type f -newer $built -print) ]]; then
  if (( unsigned )); then
    xcodebuild -quiet -project macos/GuardianShield.xcodeproj -scheme "Guardian Shield" -configuration Debug -derivedDataPath $XC \
      CURRENT_PROJECT_VERSION=$build TeamIdentifierPrefix=$TEAM. CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
  else
    xcodebuild -quiet -project macos/GuardianShield.xcodeproj -scheme "Guardian Shield" -configuration Debug -derivedDataPath $XC \
      CURRENT_PROJECT_VERSION=$build TeamIdentifierPrefix=$TEAM. -allowProvisioningUpdates build
  fi
  touch $built
fi
host=$(print -l $XC/Build/Products/Debug/*.app(N) | head -1)

scripts/cargo build --locked --release -p guardiand -p guardian-cli & service=$!
(cd app/src-tauri && cargo build --locked --release ${FEATURES:+--features=$FEATURES}) & app=$!
wait $service; wait $app

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Library"
cp -R "$host/Contents/Library/SystemExtensions" "$APP/Contents/Library/"
# macOS replaces an installed system extension only when its build number is higher. The extension gets the same
# number as the app (CURRENT_PROJECT_VERSION above); left at the project's own, every release would carry the same
# one and the update would fail with "extension category returned error".
extbuild=$(plutil -extract CFBundleVersion raw -o - "$APP"/Contents/Library/SystemExtensions/*.systemextension/Contents/Info.plist)
[[ $extbuild == <-> ]] && (( extbuild >= minimum )) || { print -u2 "the network extension has build number $extbuild, below $minimum: macOS would not replace an installed one"; exit 1 }
# The extension's Mach service must start with one of its app groups, which start with the team ID. Xcode fills in
# $(TeamIdentifierPrefix) only when it signs, so an unsigned build gets it from the command line above. Without the
# prefix macOS refuses the extension: "invalid NEMachServiceName key in its Info.plist".
service=$(plutil -extract NetworkExtension.NEMachServiceName raw -o - "$APP"/Contents/Library/SystemExtensions/*.systemextension/Contents/Info.plist)
[[ $service == $TEAM.* ]] || { print -u2 "the network extension's NEMachServiceName is '$service', it must start with $TEAM."; exit 1 }
(( unsigned )) || cp "$host/Contents/embedded.provisionprofile" "$APP/Contents/"
cp app/src-tauri/target/release/guardian-app "$APP/Contents/MacOS/Guardian Shield"
cp target/release/guardian target/release/guardiand "$APP/Contents/MacOS/"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' app/src-tauri/Cargo.toml | head -1)
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
	<key>CFBundleExecutable</key><string>Guardian Shield</string>
	<key>CFBundleIdentifier</key><string>com.mikepenz.guardianshield</string>
	<key>CFBundleName</key><string>Guardian Shield</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleIconFile</key><string>AppIcon</string>
	<key>CFBundleIconName</key><string>AppIcon</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$build</string>
	<key>LSMinimumSystemVersion</key><string>15.0</string>
	<key>LSUIElement</key><true/>
	<key>NSFaceIDUsageDescription</key><string>Confirms that you allow a package.</string>
</dict></plist>
PLIST
cp app/src-tauri/icons/dock-dark.png "$APP/Contents/Resources/"
# Assets.car has every look of the icon for macOS 26 and later, AppIcon.icns is for older ones.
xcrun actool app/src-tauri/icons/AppIcon.icon --compile "$APP/Contents/Resources" --app-icon AppIcon --platform macosx --target-device mac \
  --minimum-deployment-target 15.0 --output-partial-info-plist /dev/null --errors --warnings >&2
[[ -f "$APP/Contents/Resources/Assets.car" && -f "$APP/Contents/Resources/AppIcon.icns" ]]

# The watcher needs a permission of Apple (Endpoint Security) that this team has for development only, so a release,
# which builds unsigned, leaves it out. WATCH=0 leaves it out of a local build, as without the permission.
watcher="$APP/Contents/Helpers/Guardian Watch.app"
if (( ! unsigned )) && [[ ${WATCH:-1} != 0 ]]; then
  xcodebuild -quiet -project macos/Watch.xcodeproj -scheme "Guardian Watch" -configuration Debug -derivedDataPath $XC/watch \
    CURRENT_PROJECT_VERSION=$build -allowProvisioningUpdates build
  mkdir -p "$APP/Contents/Helpers"
  cp -R "$XC/watch/Build/Products/Debug/Guardian Watch.app" "$watcher"
fi

if (( unsigned )); then
  echo "$APP (not signed)"
  exit 0
fi

# From the inside out. The extension keeps the signature that Xcode gave it.
sign=(codesign -f -s "$IDENTITY" --options runtime --timestamp=none)
$sign -i com.mikepenz.guardianshield.daemon "$APP/Contents/MacOS/guardiand"
$sign -i com.mikepenz.guardianshield.cli "$APP/Contents/MacOS/guardian"
if [[ -d $watcher ]]; then
  # Signed again, without the leave to be debugged that Xcode adds and that the installer refuses.
  watched=$(mktemp)
  cp macos/Watch/Watch.entitlements $watched
  plutil -insert 'com\.apple\.application-identifier' -string $TEAM.com.mikepenz.guardianshield.security $watched
  plutil -insert 'com\.apple\.developer\.team-identifier' -string $TEAM $watched
  $sign --entitlements $watched "$watcher"
  rm $watched
fi
rights=$(mktemp)
sed "s/\$(TeamIdentifierPrefix)/$TEAM./" macos/Host/Host.entitlements > $rights
plutil -insert 'com\.apple\.application-identifier' -string $TEAM.com.mikepenz.guardianshield $rights
plutil -insert 'com\.apple\.developer\.team-identifier' -string $TEAM $rights
$sign --entitlements $rights "$APP"
rm $rights
codesign --verify --deep --strict "$APP"
echo "$APP"
