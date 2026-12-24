#!/bin/zsh
# Builds "Guardian Shield.app" into target/: windows, app, network extension, service and command line tool, all signed.
# Usage: scripts/bundle.sh [--fast]   --fast keeps the last build of the network extension if its files did not change.
set -e
cd "${0:h}/.."
IDENTITY=${IDENTITY:-"Apple Development"}
APP="target/Guardian Shield.app"
XC=${XC:-macos/build}
TEAM=6H5PB3KS9X

# The windows. Packages install and build in a container, never on this Mac.
container=(container); [[ -x /Library/GuardianShield/bin/guardian ]] && container=(/Library/GuardianShield/bin/guardian container)
(cd app && $container run --rm -v "$PWD":/work -w /work docker.io/library/node:lts sh -c '{ [ -d node_modules ] || npm ci --ignore-scripts; } && npm run build')

built=$XC/built
if [[ $1 != --fast || ! -e $built || -n $(find macos -path macos/build -prune -o -path '*/xcuserdata' -prune -o -type f -newer $built -print) ]]; then
  xcodebuild -quiet -project macos/GuardianShield.xcodeproj -scheme "Guardian Shield" -configuration Debug -derivedDataPath $XC -allowProvisioningUpdates build
  touch $built
fi
host=$(print -l $XC/Build/Products/Debug/*.app(N) | head -1)

scripts/cargo build --release -p guardiand -p guardian-cli & service=$!
(cd app/src-tauri && cargo build --release ${FEATURES:+--features=$FEATURES}) & app=$!
wait $service; wait $app

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Library"
cp -R "$host/Contents/Library/SystemExtensions" "$APP/Contents/Library/"
cp "$host/Contents/embedded.provisionprofile" "$APP/Contents/"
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
	<key>CFBundleVersion</key><string>$(date +%Y%m%d%H%M)</string>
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

# From the inside out. The extension keeps the signature that Xcode gave it.
sign=(codesign -f -s "$IDENTITY" --options runtime --timestamp=none)
$sign -i com.mikepenz.guardianshield.daemon "$APP/Contents/MacOS/guardiand"
$sign -i com.mikepenz.guardianshield.cli "$APP/Contents/MacOS/guardian"
rights=$(mktemp)
sed "s/\$(TeamIdentifierPrefix)/$TEAM./" macos/Host/Host.entitlements > $rights
plutil -insert 'com\.apple\.application-identifier' -string $TEAM.com.mikepenz.guardianshield $rights
plutil -insert 'com\.apple\.developer\.team-identifier' -string $TEAM $rights
$sign --entitlements $rights "$APP"
rm $rights
codesign --verify --deep --strict "$APP"
echo "$APP"
