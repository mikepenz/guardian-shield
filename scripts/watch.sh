#!/bin/zsh
# Builds "Guardian Watch.app" into target/watch: it says which program opens a file with secrets. The app has it inside
# (scripts/bundle.sh), and this is for running it on its own. It needs a development profile with Endpoint Security, and
# runs only on Macs registered with the team:
#   sudo "target/watch/Guardian Watch.app/Contents/MacOS/Guardian Watch" target/watch/places.txt "$HOME" > opens.jsonl
set -e
cd "${0:h}/.."
xcodebuild -quiet -project macos/Watch.xcodeproj -scheme "Guardian Watch" -configuration Debug -derivedDataPath macos/build/watch \
  -allowProvisioningUpdates build
out=target/watch
rm -rf $out
mkdir -p $out
cp -R "macos/build/watch/Build/Products/Debug/Guardian Watch.app" $out/
# The places of the secret scan (crates/guardian-secrets/src/sources), so the list is kept once. A folder ends in "/".
grep -rhoE 'Place::(File|FilesIn)\("[^"]*"\)' crates/guardian-secrets/src/sources \
  | sed -E 's/Place::File\("(.*)"\)/\1/; s/Place::FilesIn\("(.*)"\)/\1\//' | sort -u > $out/places.txt
echo "$out: $(wc -l < $out/places.txt | tr -d ' ') places"
