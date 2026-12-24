#!/usr/bin/env bash
set -euo pipefail

repository_root=$(cd "$(dirname "$0")/.." && pwd)
temporary_directory=$(mktemp -d "${TMPDIR:-/tmp}/declawd-textgrain-oracle.XXXXXX")

cleanup() {
  find "$temporary_directory" \( -type f -o -type l \) -delete
  find "$temporary_directory" -depth -type d -empty -delete
}
trap cleanup EXIT

commit=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1], encoding="utf-8"))["reference"]["commit"])' \
  "$repository_root/fixtures/textgrain/profile-v1.json")
upstream="$temporary_directory/textgrain"
git init --quiet "$upstream"
git -C "$upstream" fetch --quiet --depth 1 https://github.com/openai/textgrain.git "$commit"
git -C "$upstream" checkout --quiet --detach FETCH_HEAD

python3 -m venv "$temporary_directory/venv"
"$temporary_directory/venv/bin/python" -m pip install --quiet --disable-pip-version-check --require-hashes --only-binary=:all: \
  --requirement "$repository_root/reference/textgrain-verifier-requirements.txt"
"$temporary_directory/venv/bin/python" -B "$repository_root/reference/verify_textgrain_upstream.py" \
  "$upstream/textgrain.py"
