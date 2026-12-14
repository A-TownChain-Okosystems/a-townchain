"""Regression tests for immutable dependency-review commit inputs."""

from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))

import dependency_review  # noqa: E402

HEAD_SHA = "a" * 40


def test_symbolic_and_abbreviated_refs_are_rejected(monkeypatch: pytest.MonkeyPatch) -> None:
    calls: list[tuple[str, ...]] = []
    monkeypatch.setattr(dependency_review, "run", lambda *args, **kwargs: calls.append(args) or "")

    for ref in ("HEAD", "main", "abc123", "g" * 40):
        with pytest.raises(ValueError, match="full 40-character commit SHA"):
            dependency_review.validate_commit_ref(ref, "--head")

    assert calls == []


def test_commit_ref_must_resolve_to_a_commit(monkeypatch: pytest.MonkeyPatch) -> None:
    calls: list[tuple[str, ...]] = []

    def fake_run(*args: str, **kwargs: object) -> str:
        calls.append(args)
        raise RuntimeError("missing Git object")

    monkeypatch.setattr(dependency_review, "run", fake_run)
    with pytest.raises(RuntimeError, match="missing Git object"):
        dependency_review.validate_commit_ref(HEAD_SHA, "--head")

    assert calls == [("git", "cat-file", "-e", f"{HEAD_SHA}^{{commit}}")]


def test_snapshot_reads_tree_and_files_from_the_exact_sha(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    calls: list[tuple[str, ...]] = []

    def fake_run(*args: str, **kwargs: object) -> str:
        calls.append(args)
        if args[:3] == ("git", "cat-file", "-e"):
            return ""
        if args[:3] == ("git", "ls-tree", "-r"):
            return "package.json\n"
        if args[:2] == ("git", "show"):
            return json.dumps({"dependencies": {"tiny-lib": "1.0.0"}})
        raise AssertionError(f"unexpected command: {args}")

    monkeypatch.setattr(dependency_review, "run", fake_run)
    result = dependency_review.snapshot(HEAD_SHA)

    assert result["ref"] == HEAD_SHA
    assert any(args == ("git", "ls-tree", "-r", "--name-only", HEAD_SHA) for args in calls)
    assert any(args == ("git", "show", f"{HEAD_SHA}:package.json") for args in calls)
    assert result["dependencies"][0]["name"] == "tiny-lib"


def test_cli_requires_an_explicit_head_sha(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(sys, "argv", ["dependency_review.py"])
    with pytest.raises(SystemExit) as exc:
        dependency_review.main()
    assert exc.value.code == 2
