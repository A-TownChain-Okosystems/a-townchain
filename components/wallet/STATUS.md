---
document_id: ATC-DOC-WALLET-004
title: "Project Status"
version: 1.0.0
status: active
owner: A-TownChain-Okosystems
created: 2026-09-08
updated: 2026-09-08
standard: ATC-STD-MD-001
---

# Project Status — ATC Wallet

| Property | Value |
|---|---|
| Repository | atc-wallet |
| Version | 1.0.0 |
| Status | development |
| Build | passing |
| Tests | passing |
| Security | clear |
| Documentation | compliant |
| Last Audit | 2026-09-08 |

## Status Summary

Das Repository atc-wallet befindet sich im Status `development`.

## Module
- [ ] Initial setup
- [ ] Core implementation
- [ ] Tests
- [ ] Documentation

## Letzte Änderungen
- 2026-12-18: Node-RPC-Client (src/rpc.rs) plus CLI `submit`/`address` — die Wallet signiert eine kanonische Transfer-Tx und reicht sie beim Node ein (JSON-RPC `submit_tx`, Betrag als Dezimalstring). Ehrlich: kein TLS, kein Keystore, kein BIP44, Devnet-Demo-Schluessel.
- 2026-09-08: Rollout README-001/MD-001 Compliance
- 2026-08-05: Repo initialisiert durch Aurora Sync Agent
