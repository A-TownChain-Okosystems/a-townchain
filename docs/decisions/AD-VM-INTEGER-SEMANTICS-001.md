# AD-VM-INTEGER-SEMANTICS-001 — Ganzzahl-Semantik der ATC-VM

**Status:** DECIDED durch Aurora im Auftrag des Owners (08.12.2026). **Nicht** IMPLEMENTED, **nicht** TESTED, **nicht** VERIFIED.
**Grundlage:** `standards/atc/candidates/ATC-BC-003-CANDIDATE.md`, Messungen am Stand `bd79758`.
**Auftrag:** Der Owner hat die Entscheidung über die offenen Punkte O-1 bis O-5 eigenständig übertragen.
**Geltung:** nach Übernahme in `atc-standards`. Bis dahin bindet dieses Dokument nur die eigene Arbeit.

---

## 0. Warum jetzt entschieden wird

Der Entwurf `docs/decisions/VM-INTEGER-SEMANTICS-DRAFT.md` vom 11.11.2026 begründet seinen Handlungsbedarf mit einem Zustand, den es nicht mehr gibt: er behauptet, die VM laufe bei Überlauf um und Division durch Null sei kein Fehler. Gemessen am Code ist das falsch (`vm.rs:350-358`, `binop_checked` in `vm.rs:452-457`, Tests `vm.rs:622-626`). Ein Entwurf, der gegen den Code argumentiert, kann nicht Grundlage einer Ratifizierung sein. Offen ist nicht der Überlauf, offen ist die **Vorzeichenfrage** und der **Befehlssatz**.

## 1. Entscheidungen

### D1 — Generation: neue Generation ATCB-v3

**Entschieden:** Die Ganzzahl-Semantik wird in einer neuen Artefaktgeneration geführt, nicht durch Änderung von v1 oder v2.

**Grund:** `Lt` wechselt von vorzeichenlos zu vorzeichenbehaftet. Für Werte ab `2^63` ändert sich das Ergebnis eines bereits existierenden Befehls. Wer das in v1/v2 hineinändert, deutet vorhandene Artefakte um, und genau das ist bei Capabilities bereits als Fehler festgestellt worden. Eine neue Generation macht die Änderung sichtbar und prüfbar: der Verifier lehnt v3-Befehle in v1/v2 ab, so wie er heute `V2OpInV1` behandelt.

**Folge:** v1 und v2 bleiben unverändert und weiter gültig. Kein Re-Encoding alter Artefakte.

### D2 — Eine Interpretation: `i64` für alle Ganzzahlbefehle

**Entschieden:** Alle Ganzzahlbefehle interpretieren den 64-Bit-Wert als `i64` im Zweierkomplement. Es gibt keine vorzeichenlosen Varianten.

**Grund:** Zwei Interpretationen auf demselben Stapel sind die Ursache des heutigen Divergenzbefunds. Eine einzige Interpretation macht `Lt`, `Add` und `Div` untereinander konsistent, ohne dass der Programmierer die Befehlswahl wechseln muss.

**Folge:** Wer vorzeichenlos rechnen will, muss es im Vertrag ausdrücken, nicht über die Befehlswahl. Eine vorzeichenlose Arithmetik wird ausdrücklich nicht Teil von v3.

### D3 — Literale: kein `PushI64`, `Push` trägt Bitmuster

**Entschieden:** Es bleibt bei `Push(u64)`. Der Befehl trägt ein Bitmuster, keine Zahl. Die Deutung als `i64` erfolgt durch die rechenenden Befehle.

**Grund:** Ein zweiter Literalbefehl erzeugt zwei Kodierungen für denselben Wert und damit eine stille Mehrdeutigkeit im Artefakt. Die Trennung von Bitmuster und Deutung ist das Modell, das sich bei Stack-Maschinen durchgesetzt hat, und sie hält den Befehlssatz klein.

**Folge:** Negative Konstanten entstehen als Zweierkomplement über `Push`. Der Compiler muss das beim Lowering erzeugen. Die Dokumentation muss ausdrücklich sagen, dass `Push` keine Zahl ist.

### D4 — Überlauf, Division, Modulo, Negation

**Entschieden:**

| Operation | Verhalten |
|---|---|
| `Add`, `Sub`, `Mul` | geprüft, Überlauf ist ein Abbruch (`ArithmeticOverflow`) |
| `Div` durch 0 | Abbruch (`DivisionByZero`) |
| `Div` mit `MIN / -1` | Abbruch (`ArithmeticOverflow`), Ergebnis nicht darstellbar |
| `Div` sonst | Abschneiden zur Null hin |
| `Mod` durch 0 | Abbruch (`DivisionByZero`) |
| `Mod` mit `MIN % -1` | **0**, kein Abbruch |
| `Mod` sonst | Rest mit Vorzeichen des Dividenden, `a - (a / b) * b` |
| `Neg` | kein eigener Befehl, Lowering als `Push(0)`, `Swap`, `Sub` |

**Grund für `MIN % -1` = 0:** Der Rest ist mathematisch exakt null, es gibt keinen Überlauf im Rest. Wer hier `checked_rem` verwendet, bekommt `None` und würde fälschlich abbrechen. Diese Zeile steht hier, weil die naive Umsetzung genau diesen Fehler macht.

**Grund für `Mod` als Befehl:** Eine exakte Herabsetzung auf `Div` ist mit der heutigen Stapeldisziplin nicht möglich. `a - (a/b)*b` braucht drei Werte gleichzeitig auf dem Stapel, und es gibt weder `Rot` noch `Over`. Eine Schleife wäre korrekt, aber ihre Schrittzahl und damit ihre Gebühren hingen von den Werten ab, was die Abrechnung unvorhersehbar macht. `Mod` kostet wie `Div`.

**Grund für `Neg` ohne Befehl:** `0 - a` ist exakt, kostet drei Befehle und braucht keinen neuen Opcode. Überlauf bei `MIN` wird dabei vom geprüften `Sub` korrekt als Abbruch behandelt.

### D5 — Kennungen: Abbruchcodes im Raum `0x1000`, Rücklaufcodes unverändert

**Entschieden:** Rücklaufcodes bleiben `E01` bis `E06` in `Reverted(u64)`. Abbruchcodes erhalten einen eigenen Raum ab `0x1000` und werden mit der Generation v3 wirksam, in einer Aktivierung.

**Grund:** Rücklauf und Abbruch sind verschiedene Dinge: der eine gibt Geld zurück und liefert einen Code, der andere beendet die Ausführung ohne Rückgabe. Sie in einen Raum zu legen, macht aus einem Abbruch einen scheinbaren Rücklauf. Die Aktivierung erfolgt zusammen mit D1, weil zwei Protokollaktivierungen teurer und fehleranfälliger sind als eine.

**Zuweisung (Vorschlag, in der Umsetzung zu bestätigen):**

| Code | Bedeutung |
|---|---|
| `0x1000` | `StackUnderflow` |
| `0x1001` | `StackLimitExceeded` |
| `0x1002` | `StorageLimitExceeded` |
| `0x1003` | `ProgramTooLarge` |
| `0x1004` | `InvalidJump` |
| `0x1005` | `DivisionByZero` |
| `0x1006` | `ArithmeticOverflow` |
| `0x1007` | `OutOfGas` |
| `0x1008` | `InvalidProgram` |
| `0x1009` | `Context` |
| `0x100A` | `AssertFailed` |
| `0x100B` | `InvalidRevertCode` |
| `0x100C` | `V2OpInV1` |
| `0x100D` | `UnreachableCode` |
| `0x100E` | `ExecutionStepLimitExceeded` (reserviert, SB-01) |

Regel: keine Umnummerierung. Ein einmal vergebener Code bleibt für immer an seine Bedeutung gebunden, auch wenn die Variante im Code verschwindet.

### D6 — Der Entwurf ist überholt

**Entschieden:** `VM-INTEGER-SEMANTICS-DRAFT.md` wird als überholt gekennzeichnet und ist keine Entscheidungsgrundlage mehr. Die Datei bleibt als Zeitdokument stehen, erhält aber einen Hinweis auf dieses Dokument.

## 2. Was das für den Bestand bedeutet

| Bereich | Folge |
|---|---|
| Artefakte v1, v2 | unverändert, weiter gültig, kein Re-Encoding |
| Artefakte v3 | neuer Generationseintrag, Verifier lehnt v3 in v1/v2 ab |
| Gebührentabelle | neue Version mit `Mod`; ohne Versionsbindung ist die Erweiterung nicht zulässig |
| Referenz `atc-core` | muss auf dieselben Regeln gebracht werden, inklusive `MIN % -1` |
| Differentialtests | Divergenzmarker bleibt, bis beide Wege dieselben Werte liefern |
| Konsens | Änderung ist Protokollaktivierung, keine lokale Einstellung |

## 3. Testmatrix (verbindlich bei Umsetzung)

| Fall | Erwartung |
|---|---|
| `2^62 * 4` | Abbruch `ArithmeticOverflow` |
| `0 - 1` | `-1` |
| `-1 < 1` | `1` (wahr) |
| `MIN / -1` | Abbruch `ArithmeticOverflow` |
| `MIN % -1` | `0`, kein Abbruch |
| `7 % 3` | `1` |
| `-7 % 3` | `-1` |
| `7 % -3` | `1` |
| `a / 0`, `a % 0` | Abbruch `DivisionByZero` |
| `Neg(MIN)` | Abbruch `ArithmeticOverflow` |
| `Push(0xFFFF...FFFF)`, `Lt` gegen `1` | `1`, also negativ |
| v3-Befehl in v2-Artefakt | Abbruch, nicht Rücklauf |

Jeder Fall gilt für beide Wege, Referenz und Kette, mit identischem Ergebnis.

## 4. Was ausdrücklich nicht entschieden ist

- Kein Implementierungsauftrag. Es wird kein Code geändert, bis die Spezifikation in `atc-standards` übernommen ist.
- Keine Schiebe- oder Bitbefehle, keine 128-Bit-Zwischenbreite, keine vorzeichenlose Arithmetik.
- Keine Aussage zu Gebührenhöhe für `Mod`, nur dass sie der von `Div` folgt.
- Nested Execution bleibt gesperrt und ist von dieser Entscheidung nicht berührt.
- SB-01 (`ExecutionStepLimitExceeded`) bleibt bei der bereits getroffenen Entscheidung: eigene Kennung, nicht `E03`, nicht `E06`; der Platzhalter `0x100E` ist reserviert, nicht vergeben.

## 5. Begründung der Reihenfolge

Diese Entscheidung schließt die letzte offene Semantikfrage der VM, die ohne Konsensrisiko beantwortbar war. Sie ist bewusst vor der Implementierung getroffen: eine Semantik, die erst beim Schreiben von Code entsteht, wird von den Tests definiert, die zufällig zuerst geschrieben wurden. Das ist bei diesem Projekt bereits einmal passiert, siehe Divergenzbefund.

Die nächste Entscheidung, die ansteht, ist nicht die VM, sondern der Admission-Punkt (`AD-EXEC-KERNEL-ENFORCEMENT`): solange nicht feststeht, wer Code einbringen darf, ist jede VM-Semantik nur für bereits freigegebenen Code relevant.
