#!/bin/zsh
# Rebuilds the preview of the app (every screen, made-up data) and takes the pictures of the README and the website into site/art.
# The web part is installed and built in a container, never on this Mac. Needs Chrome. Usage: scripts/screenshots.sh
set -e
cd "${0:h}/.."
container=(container); [[ -x /Library/GuardianShield/bin/guardian ]] && container=(/Library/GuardianShield/bin/guardian container)
(cd app && $container run --rm -v "$PWD":/work -w /work docker.io/library/node:lts sh -c '{ [ -d node_modules ] || npm ci --ignore-scripts; } && npx vite build --mode preview')
python3 -I scripts/screenshots.py "${1:-site/art}"
