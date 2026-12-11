# Genesis Franchise Factory — Engine Boundary

## Canonical ownership

The canonical GFF implementation is the standalone repository [genesis-franchise-factory](https://github.com/A-TownChain-Okosystems/genesis-franchise-factory), as declared by standards/registry/repositories.yaml under genesis_content_factory.canonical_repo. The monorepo path ai/genesis-franchise-factory/ is its synchronized subtree mirror.

This directory, ai/genesis-engine/franchise_factory/, is **not** a second canonical implementation. Its local gff/ package is a divergent integration/reference copy:

- core.py, dao.py, lifecycle.py and spec_loader.py differ from the canonical package.
- workflows.py, artifacts.py and game_factory.py are additional engine-side modules not yet present in the canonical GFF repository at the audited revision.
- tests/test_integration.py imports the local copy directly. This proves test coverage of that copy, not production runtime integration.

## Required consolidation

1. Port the engine-only workflow, artifact/provenance and game-factory capabilities into the canonical GFF repository without dropping behavior or tests.
2. Select and document one package/dependency boundary from Genesis Engine to canonical GFF.
3. Replace local duplicate domain modules with the selected integration boundary; do not retain parallel implementations.
4. Run the canonical GFF test and quality gates, then the Genesis Engine integration tests against the exact canonical GFF revision.
5. Record exact source SHAs, workflow/job evidence and residual integration boundaries before marking the subsystem integrated.

Until those gates pass, this directory is **DUPLICATE_IMPLEMENTATION / INTEGRATION_PENDING**, not production-ready and not a separate SSOT.

## Runtime boundaries

The canonical GFF currently documents the GCL bus, ATC-VM/Chain binding, store/publishing adapters and DAO contract deployment as open integration work. Genesis Engine must not imply that these boundaries are implemented merely because the local Python tests pass. External AI providers and side effects must remain behind injected, authorized adapters.
