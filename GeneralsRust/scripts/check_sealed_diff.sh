#!/usr/bin/env bash
# Fail if a diff from <base> touches or removes a seal without an Unseal line.
# Usage: scripts/check_sealed_diff.sh <base-ref>       # committed range
#        scripts/check_sealed_diff.sh --working-tree   # staged and unstaged edits
# Unseal form (in a commit message in base..HEAD):
#   Unseal: <path> — <reason>
# Path must match a sealed module path (GeneralsRust-relative) exactly or as a prefix.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$ROOT/.." && pwd)"
BASE="${1:-}"
if [[ -z "$BASE" ]]; then
  echo "usage: $0 <base-ref> | --working-tree" >&2
  exit 2
fi

python3 - "$REPO" "$BASE" <<'PYTHON'
import re, sys, subprocess, tomllib
from pathlib import Path

repo, base = sys.argv[1:]
preflight = base == "--working-tree"
if preflight:
    base = "HEAD"
git = ["git", "-C", repo]
registry = "GeneralsRust/sealed_modules.toml"
merge_base = subprocess.check_output(git + ["merge-base", base, "HEAD"], text=True).strip()

def sealed_modules_at(revision):
    # Older commits may predate the registry. If HEAD removes an entry,
    # the committed base registry still supplies the protected path.
    result = subprocess.run(
        git + ["show", f"{revision}:{registry}"],
        capture_output=True,
        text=True,
    )
    return {
        row["path"].strip("/"): row
        for row in tomllib.loads(result.stdout).get("module", [])
    }

previous_paths = set(sealed_modules_at(merge_base))
modules = sealed_modules_at("HEAD")
current_paths = set(modules)
sealed_paths = previous_paths | current_paths
if not sealed_paths:
    print("no sealed modules; diff check ok")
    sys.exit(0)

# A new seal must carry the C++ comparison and be free of local TLS,
# including test-only fallbacks. Inspect committed sources, as for the diff.
added = current_paths - previous_paths
if added:
    sys.path.insert(0, str(Path(repo) / "GeneralsRust/Code/Main/scripts"))
    from check_unsafe_contracts import strip_comments_and_literals

    disallowed = re.compile(
        r"\bthread_local\s*!|\b(?:allow|expect)\s*\([^)]*?\bdead_code\b"
    )
    def tracked_files(path):
        paths = subprocess.check_output(git + ["ls-tree", "-r", "--name-only", "-z", "HEAD", "--", path])
        return [p.decode() for p in paths.split(b"\0") if p]

    errors = []
    for path in sorted(added):
        row = modules[path]
        for field in ("cpp", "evidence"):
            value = row.get(field, "")
            if not value or not tracked_files(value):
                errors.append(f"{path}: {field} must name a tracked comparison source or artifact")
        sources = [p for p in tracked_files("GeneralsRust/" + path) if p.endswith(".rs")]
        if not sources:
            errors.append(f"{path}: seal has no tracked Rust sources")
        for source in sources:
            content = subprocess.check_output(git + ["show", "HEAD:" + source], text=True)
            code = strip_comments_and_literals(content)
            for match in disallowed.finditer(code):
                line = code.count("\n", 0, match.start()) + 1
                errors.append(f"{source}:{line}: {match.group().strip()} in proposed seal")
    if errors:
        sys.exit("\n".join(errors))

def changed_paths(*revisions):
    paths = subprocess.check_output(
        git + ["diff", "--name-only", "--no-renames", "-z", *revisions], text=True,
    )
    return {
        path[len("GeneralsRust/"):] for path in paths.split("\0")
        if path.lower().startswith("generalsrust/")
    }

# Inspect each side of the index separately. An unstaged undo must not
# hide a staged edit. The committed range remains the authority in CI.
changed = (changed_paths("--cached", "HEAD") | changed_paths()
           if preflight else changed_paths(merge_base, "HEAD"))

touched = {(path, path) for path in previous_paths - current_paths}
for path in changed:
    for sealed in previous_paths:
        if path == sealed or path.startswith(sealed + "/"):
            touched.add((path, sealed))

if not touched:
    print("no sealed paths touched; ok")
    sys.exit(0)

if preflight:
    for sealed in sorted({sealed for _, sealed in touched}):
        print(f"Required commit line: Unseal: {sealed} — <reason>", file=sys.stderr)
    sys.exit(1)

# Collect Unseal lines from commits in range
log = subprocess.check_output(
    git + ["log", "--format=%B", f"{merge_base}..HEAD"],
    text=True,
)
# Unseal: path — reason   (em-dash or double-hyphen or ASCII ---)
unseal_re = re.compile(
    r"(?im)^Unseal:\s*(\S+)\s*[—–-]{1,3}\s*.+$"
)
unsealed = set()
for m in unseal_re.finditer(log):
    unsealed.add(m.group(1).strip().strip("/"))

failed = False
for ch, sp in sorted(touched):
    allowed = any(ch == path or ch.startswith(path + "/") for path in unsealed)
    if not allowed:
        print(
            f"FAIL: sealed path touched without Unseal: {ch} (sealed as {sp})",
            file=sys.stderr,
        )
        failed = True

if failed:
    print(
        "Add a commit message line: Unseal: <path> — <reason>",
        file=sys.stderr,
    )
    sys.exit(1)

print("sealed touches covered by Unseal; ok")
PYTHON
