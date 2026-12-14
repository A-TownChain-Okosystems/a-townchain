"""Regression tests for immutable dependency-review commit inputs."""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path
from unittest import mock

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))

import dependency_review  # noqa: E402

HEAD_SHA = "a" * 40


class CommitIdentityTests(unittest.TestCase):
    def test_symbolic_and_abbreviated_refs_are_rejected(self) -> None:
        with mock.patch.object(dependency_review, "run") as run:
            for ref in ("HEAD", "main", "abc123", "g" * 40):
                with self.subTest(ref=ref):
                    with self.assertRaisesRegex(ValueError, "full 40-character commit SHA"):
                        dependency_review.validate_commit_ref(ref, "--head")
            run.assert_not_called()

    def test_commit_ref_must_resolve_to_a_commit(self) -> None:
        with mock.patch.object(
            dependency_review, "run", side_effect=RuntimeError("missing Git object")
        ) as run:
            with self.assertRaisesRegex(RuntimeError, "missing Git object"):
                dependency_review.validate_commit_ref(HEAD_SHA, "--head")
        run.assert_called_once_with("git", "cat-file", "-e", f"{HEAD_SHA}^{{commit}}")

    def test_snapshot_reads_tree_and_files_from_the_exact_sha(self) -> None:
        calls: list[tuple[str, ...]] = []

        def fake_run(*args: str, **kwargs: object) -> str:
            calls.append(args)
            if args[:3] == ("git", "cat-file", "-e"):
                return ""
            if args[:3] == ("git", "ls-tree", "-r"):
                return "package.json\\n"
            if args[:2] == ("git", "show"):
                return json.dumps({"dependencies": {"tiny-lib": "1.0.0"}})
            raise AssertionError(f"unexpected command: {args}")

        with mock.patch.object(dependency_review, "run", side_effect=fake_run):
            result = dependency_review.snapshot(HEAD_SHA)

        self.assertEqual(result["ref"], HEAD_SHA)
        self.assertIn(("git", "ls-tree", "-r", "--name-only", HEAD_SHA), calls)
        self.assertIn(("git", "show", f"{HEAD_SHA}:package.json"), calls)
        self.assertEqual(result["dependencies"][0]["name"], "tiny-lib")

    def test_cli_requires_an_explicit_head_sha(self) -> None:
        with mock.patch.object(sys, "argv", ["dependency_review.py"]):
            with self.assertRaises(SystemExit) as exc:
                dependency_review.main()
        self.assertEqual(exc.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
