#!/usr/bin/env python3
"""Generate the source-contract digest manifest used for release pinning."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "release-manifest-v1.json"
ARCHIVE_ROOT = "experiments/declawd-v2-attempt-1"
ARCHIVE_FILES = (
    "README.md",
    "archive-manifest.json",
    "docs/PLAN-V2.md",
    "docs/V2-RESULTS.md",
    "fixtures/candidate-review-v2.json",
    "fixtures/corpus.json",
    "fixtures/perturbations.json",
    "fixtures/profile-v2.json",
    "fixtures/registration-v2.json",
    "fixtures/rewrite.json",
    "fixtures/seed-v2.json",
    "fixtures/template-v2.json",
    "reference/calibrate_v2.py",
    "reference/candidate_review.py",
    "reference/declawd.py",
    "reports/calibration-report-v2.json",
    "reports/evaluation-report-v2.json",
    "vectors/controlled-removal-v2.json",
    "vectors/scoring-v2.json",
)
FILES = (
    "SYNTHID_THIRD_PARTY_NOTICES.md",
    "docs/PLAN-V2.md",
    "docs/V2-RESULTS.md",
    "evidence/synthid/CC-BY-4.0.txt",
    "evidence/synthid/README.md",
    "evidence/synthid/dathathri-2024-synthid-text.pdf",
    "fixtures/c2pa/signed-fixture-manifest.json",
    "fixtures/c2pa/signed.jpg",
    "fixtures/c2pa/signed.png",
    "fixtures/c2pa/source.jpg",
    "fixtures/c2pa/source.png",
    "fixtures/candidate-review-v2.json",
    "fixtures/corpus.json",
    "fixtures/perturbations.json",
    "fixtures/profile-v1.json",
    "fixtures/profile-v2.json",
    "fixtures/registration-v1.json",
    "fixtures/registration-v2.json",
    "fixtures/rewrite.json",
    "fixtures/seed-v2.json",
    "fixtures/synthid/distribution-v1.json",
    "fixtures/synthid/environment-v1.json",
    "fixtures/synthid/gemma-2b-it-input-v1.json",
    "fixtures/synthid/gpt2-input-v1.json",
    "fixtures/synthid/gpt2-trace-v1.json",
    "fixtures/synthid/profile-v1.json",
    "fixtures/synthid/registered-edits-v1.json",
    "fixtures/synthid/sampling-table-v1.bin",
    "fixtures/synthid/trace-eos-v1.json",
    "fixtures/synthid/trace-prepared-v1.json",
    "fixtures/synthid/trace-repeated-v1.json",
    "fixtures/synthid/trace-short-v1.json",
    "fixtures/template.json",
    "fixtures/template-v2.json",
    "fixtures/textgrain/blake3-vectors-v1.json",
    "fixtures/textgrain/profile-v1.json",
    "fixtures/textgrain/published-values-v1.json",
    "fixtures/textgrain/trace-marked-v1.json",
    "fixtures/textgrain/trace-repeated-v1.json",
    "fixtures/textgrain/trace-short-v1.json",
    "fixtures/textgrain/trace-unmarked-v1.json",
    "reports/calibration-report-v1.json",
    "reports/calibration-report-v2.json",
    "reports/evaluation-report-v1.json",
    "reports/evaluation-report-v2.json",
    "reference/calibrate.py",
    "reference/calibrate_v2.py",
    "reference/candidate_review.py",
    "reference/declawd.py",
    "reference/generate_synthid_table.py",
    "reference/python-audit-tool-requirements.txt",
    "reference/synthid-runner-linux-cpu.lock",
    "reference/synthid-runner-lock-v1.json",
    "reference/synthid-runner-install-requirements.txt",
    "reference/synthid-runner-requirements.txt",
    "reference/synthid_model_runner.py",
    "reference/synthid_reference.py",
    "reference/textgrain-verifier-requirements.txt",
    "reference/textgrain_reference.py",
    "reference/verify_synthid_upstream.py",
    "reference/verify_textgrain_upstream.py",
    "spec/report-v1.schema.json",
    "spec/synthid-distribution-v1.schema.json",
    "spec/synthid-profile-v1.schema.json",
    "spec/synthid-score-v1.schema.json",
    "spec/synthid-trace-v1.schema.json",
    "spec/synthid-v1.md",
    "spec/textgrain-profile-v1.schema.json",
    "spec/textgrain-score-v1.schema.json",
    "spec/textgrain-trace-v1.schema.json",
    "spec/textgrain-v1.md",
    "spec/unicode-registry-v1.json",
    "spec/unicode-registry-v2.json",
    "vectors/controlled-removal-v1.json",
    "vectors/controlled-removal-v2.json",
    "vectors/report-v1.json",
    "vectors/scoring-v1.json",
    "vectors/scoring-v2.json",
    "vectors/unicode-v1.json",
    "vectors/unicode-v2.json",
) + tuple(f"{ARCHIVE_ROOT}/{name}" for name in ARCHIVE_FILES)


def render(release: str, source_revision: str | None) -> str:
    files = []
    for name in FILES:
        data = (ROOT / name).read_bytes()
        files.append({
            "path": name,
            "byte_length": len(data),
            "sha256": hashlib.sha256(data).hexdigest(),
        })
    document = {
        "schema": "declawd.release-manifest/v1",
        "release": release,
        "source_revision": source_revision,
        "files": files,
    }
    return json.dumps(document, indent=2, ensure_ascii=False) + "\n"


def write_manifest(
    destination: Path, release: str, source_revision: str | None
) -> None:
    """Write canonical UTF-8 bytes without platform newline translation."""
    destination.write_bytes(render(release, source_revision).encode("utf-8"))


def main() -> int:
    parser = argparse.ArgumentParser()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    parser.add_argument("--release", default=f"v{version}-source-contract")
    parser.add_argument("--source-revision")
    parser.add_argument("--output", type=Path, default=OUTPUT)
    args = parser.parse_args()
    destination = args.output if args.output.is_absolute() else ROOT / args.output
    write_manifest(destination, args.release, args.source_revision)
    try:
        label = destination.relative_to(ROOT)
    except ValueError:
        label = destination
    print(f"wrote {label}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
