#!/usr/bin/env bash
set -euo pipefail

node scripts/release-evidence.mjs verify release-out
tag=$GITHUB_REF_NAME
repo=$GITHUB_REPOSITORY
sha=$GITHUB_SHA
[[ "$(gh api "repos/$repo/commits/$tag" --jq .sha)" == "$sha" ]]
[[ "${IMMUTABLE_RELEASES_VERIFIED:-false}" == 'true' ]] ||
  { echo 'Enable immutable releases before publishing.' >&2; exit 1; }

if gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
  echo 'A release for this tag already exists; preserve it and reconcile manually.' >&2
  exit 1
fi

for asset in release-out/*; do
  gh attestation verify "$asset" --repo "$repo" --source-digest "$sha" \
    --signer-workflow "$repo/.github/workflows/build-and-release.yml"
done
flags=()
is_prerelease=$(node -p "require('./package.json').isPrerelease")
if [[ "$is_prerelease" == 'true' ]]; then flags+=(--prerelease); fi
node -p "require('./release-out/latest.json').notes" > release-notes.txt

manifest='latest.json'
if [[ "$is_prerelease" != 'true' ]]; then
  previous_state=$(gh api "repos/$repo/contents/$manifest?ref=main")
  previous_blob=$(jq -er .sha <<< "$previous_state")
  previous_version=$(jq -er '.content | @base64d | fromjson | .version' <<< "$previous_state")
  VERSION_BEFORE="$previous_version" node -e '
    const before = process.env.VERSION_BEFORE.split(".").map(Number);
    const after = require("./release-out/latest.json").version.split(".").map(Number);
    const first = after.findIndex((component, index) => component !== before[index]);
    if (before.length !== 3 || !before.every(Number.isSafeInteger) || first === -1 || after[first] <= before[first]) {
      throw new Error("Stable version is not newer than the existing update manifest");
    }'
fi

gh release create "$tag" release-out/* --repo "$repo" --verify-tag --draft "${flags[@]}" \
  --title "LuminaKraft Launcher $tag" --notes-file release-notes.txt
mkdir readback
gh release download "$tag" --repo "$repo" --pattern '*' --dir readback
node scripts/release-evidence.mjs verify readback
cmp release-out/SHA256SUMS.txt readback/SHA256SUMS.txt
[[ "$(gh api "repos/$repo/commits/$tag" --jq .sha)" == "$sha" ]]
if [[ "$is_prerelease" == 'true' ]]; then
  gh release edit "$tag" --repo "$repo" --draft=false --prerelease --latest=false
  exit 0
fi

[[ "$(gh api "repos/$repo/contents/$manifest?ref=main" --jq .sha)" == "$previous_blob" ]]
gh release edit "$tag" --repo "$repo" --draft=false --latest
gh release verify "$tag" --repo "$repo"
gh api --method PUT "repos/$repo/contents/$manifest" \
  -f branch=main -f sha="$previous_blob" -f message="Update launcher manifest for $tag" \
  -f content="$(base64 -w0 release-out/latest.json)" > /dev/null
gh api "repos/$repo/contents/$manifest?ref=main" --jq .content | base64 -d | cmp release-out/latest.json -
