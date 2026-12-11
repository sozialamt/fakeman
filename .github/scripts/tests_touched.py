"""Fail when a change edits crate sources without touching any tests.

Usage: tests_touched.py <base> <head>

Sources are files under crates/*/src/. A change counts as touching tests when it
changes a file under crates/*/tests/, a tests.rs or *_tests.rs file, anything in
a fixtures/ directory, or a line in a .rs file at or below its first
#[cfg(test)] attribute.
"""

import re
import subprocess
import sys

SOURCE = re.compile(r"^crates/[^/]+/src/")
TEST_FILE = re.compile(r"(^crates/[^/]+/tests/|(^|/)(\w+_)?tests\.rs$|(^|/)fixtures/)")
HUNK = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def first_cfg_test(rev, path):
    try:
        text = git("show", f"{rev}:{path}")
    except subprocess.CalledProcessError:
        return None
    for number, line in enumerate(text.splitlines(), 1):
        if line.strip().startswith("#[cfg(test)]"):
            return number
    return None


def touches_test_module(base, head, path):
    new_start = first_cfg_test(head, path)
    old_start = first_cfg_test(base, path)
    if new_start is None and old_start is None:
        return False
    diff = git("diff", "--unified=0", base, head, "--", path)
    for line in diff.splitlines():
        match = HUNK.match(line)
        if not match:
            continue
        old_line, old_count = int(match[1]), int(match[2] or 1)
        new_line, new_count = int(match[3]), int(match[4] or 1)
        if new_count and new_start is not None and new_line + new_count - 1 >= new_start:
            return True
        if old_count and old_start is not None and old_line + old_count - 1 >= old_start:
            return True
    return False


def main():
    base, head = sys.argv[1], sys.argv[2]
    merge_base = git("merge-base", base, head).strip()
    changed = git("diff", "--name-only", merge_base, head).split()
    sources = [path for path in changed if SOURCE.match(path) and not TEST_FILE.search(path)]
    if not sources:
        print("No crate sources changed.")
        return 0
    tests = [path for path in changed if TEST_FILE.search(path)]
    tests += [
        path
        for path in sources
        if path.endswith(".rs") and touches_test_module(merge_base, head, path)
    ]
    if tests:
        print("Tests touched:")
        print("\n".join(f"  {path}" for path in tests))
        return 0
    print("Crate sources changed without any test changes:")
    print("\n".join(f"  {path}" for path in sources))
    print("Add or update a test, or add the no-tests-needed label to the pull request.")
    return 1


if __name__ == "__main__":
    sys.exit(main())
