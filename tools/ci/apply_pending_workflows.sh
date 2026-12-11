#!/usr/bin/env bash
# SCR-0146: uebernimmt vorbereitete Workflow-Dateien nach .github/workflows/.
# Fail-closed: erst alle Quellen/Ziele pruefen, dann ausschliesslich fehlende Ziele anlegen.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SRC="$ROOT/.ci/pending-workflows"
DST="$ROOT/.github/workflows"
FILES=(ruff.yml markdownlint.yml codeql.yml)
CONFLICT=0

# Phase 1: vollstaendige Vorpruefung. Keine Datei wird in dieser Phase veraendert.
if [[ ! -d "$DST" ]]; then
  echo "ABBRUCH: Zielverzeichnis fehlt: $DST" >&2
  exit 1
fi

for f in "${FILES[@]}"; do
  if [[ ! -f "$SRC/$f" ]]; then
    echo "FEHLT: Quelldatei $SRC/$f" >&2
    CONFLICT=1
    continue
  fi

  if [[ -e "$DST/$f" ]] && ! cmp -s -- "$SRC/$f" "$DST/$f"; then
    echo "KONFLIKT: Ziel existiert mit abweichendem Inhalt: $DST/$f" >&2
    CONFLICT=1
  fi
done

if [[ "$CONFLICT" -ne 0 ]]; then
  echo "ABBRUCH: Vorpruefung fehlgeschlagen; keine Datei wurde kopiert." >&2
  exit 1
fi

# Phase 2: nur fehlende Ziele erstellen; bestehende Ziele niemals ueberschreiben.
for f in "${FILES[@]}"; do
  if [[ -f "$DST/$f" ]]; then
    echo "UNVERAENDERT: $f (Quelle und Ziel sind identisch)"
  else
    cp -- "$SRC/$f" "$DST/$f"
    echo "ANGELEGT: $f"
  fi
done

echo
echo "Abgeschlossen: keine vorhandene Zieldatei wurde ueberschrieben."
echo "Naechster Schritt: git diff -- .github/workflows/ und Aenderungen separat pruefen."
