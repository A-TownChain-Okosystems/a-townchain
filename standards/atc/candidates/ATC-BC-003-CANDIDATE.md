# ATC-BC-003-CANDIDATE — Ganzzahl-Semantik (ATCB-v3)

**Status:** KANDIDAT · nicht normativ · **ändert ATC-BC-001 und ATC-BC-002 nicht**
**Datum:** 2026-12-08 · **Bezugsstand:** `a-townchain` main `bd79758`, frischer Klon
**Nachtrag 08.12.2026:** Die fünf offenen Punkte O-1 bis O-5 sind entschieden, siehe `docs/decisions/AD-VM-INTEGER-SEMANTICS-001.md`. Dieses Dokument bleibt als Begründungsstand stehen und entscheidet weiterhin nichts.
**Geltung nach** Ratifizierung in `atc-standards`
**Kein Code, keine Implementierungsfreigabe.** Dieses Dokument entscheidet nichts.

---

## 1. Anlass

Der Entwurf `docs/decisions/VM-INTEGER-SEMANTICS-DRAFT.md` (11.11.2026) benennt fünf
offene Fragen und stützt sich dabei auf einen Ist-Stand, der **nicht mehr stimmt**.
Die VM hat seit dem Umbau vom 09.11.2026 geprüfte Arithmetik; der Entwurf behauptet
weiterhin, sie laufe um. Dieses Dokument korrigiert die Prämisse, grenzt die
tatsächlich offenen Punkte ab und schlägt Festlegungen vor.

### 1.1 Gemessener Ist-Stand

| Stelle | Befund | Beleg |
|---|---|---|
| Befehle | 19 Varianten: `Push`, `Add`, `Sub`, `Mul`, `Div`, `Dup`, `Swap`, `Jump`, `JumpIfNotZero`, `Eq`, `Lt`, `Load`, `Store`, `Caller`, `JumpIfZero`, `Halt`, `Assert`, `Revert`, `RevertIf` | `components/vm/src/vm.rs:14-35` |
| `Add`, `Sub`, `Mul` | geprüft, Abbruch bei Überlauf | `vm.rs:350-352`, `binop_checked` `vm.rs:452-457` |
| `Div` | geprüft, `DivisionByZero` bei Nullnenner | `vm.rs:353-358` |
| `Lt` | **vorzeichenlos** auf `u64` | `vm.rs:360` |
| `Eq` | Bitmustervergleich | `vm.rs:359` |
| Überlauf | eigener Fehler `ArithmeticOverflow`, durch Tests belegt | `vm.rs:45`, Tests `vm.rs:622-626` |
| `VmError` | 15 Varianten, **keine** numerische Kennung | `vm.rs:38-53` |
| `ContextError` | 6 Varianten, keine Kennung | `context.rs:15-22` |
| `ArtifactError` | trägt bereits Kennungen `E-001` bis `E-012` und `E-081` | `artifact.rs:46ff` |
| Testlage | 57 Lib-Tests grün | `cargo test -p atc-vm --lib`, 08.12.2026 |

### 1.2 Was daraus folgt

Drei der fünf Fragen des Entwurfs sind durch den Code beantwortet:
**F3 (Überlauf)** ist ein Trap, **F4 (Division durch Null)** ist ein Trap,
**F1 (Breite)** ist faktisch 64 Bit. Der Entwurf ist in seiner Begründung überholt,
nicht in seiner Zielrichtung.

Offen sind **Signedness, fehlende Befehle und die Kennungen der Laufzeitfehler.**

---

## 2. Die vier tatsächlich offenen Lücken

**G-1 Signedness.** `Lt` vergleicht `u64`. Ein Wert ab `2^63` ist damit größer als
jeder kleine Wert, in Zweierkomplement-Interpretation aber negativ. Der Referenzweg
(`atc-core`) rechnet mit `i64`. Für Werte ab `2^63` kehrt sich das Vergleichsergebnis um.

**G-2 Fehlende Befehle.** Der Befehlssatz kennt kein `Mod`, kein `Neg`, kein
`Gt`/`Ge`/`Ne` und kein `PushI64`. Der Referenzweg kennt `%` und unäres Minus. Was
auf der Kette keinen Befehl hat, kann dort nicht ausgeführt werden. Das ist keine
Semantikfrage, sondern eine Lücke im Befehlssatz.

**G-3 Kennungen der Laufzeitfehler.** `ArtifactError` trägt Kennungen, `VmError`
und `ContextError` nicht. 15 plus 6 Varianten ohne numerische Kennung lassen sich
nicht bytegenau in einem Beleg transportieren; zwei Implementierungen können
verschiedene Fehler als denselben melden.

**G-4 Kennungen nur in der Spezifikation.** ATC-BC-002 legt in Zeilen 45 bis 50 die
Rücklaufcodes E01 bis E06 fest (E01 Prüfung, E02 Rücklauf, E03 Gas, E04 Stapel,
E05 Speicher, E06 Aufruftiefe), Zeile 128 bindet unzureichendes Gas an E03, Zeile 197
reserviert E06 unveränderlich für die Tiefe, Zeile 56 verlangt für einen unbekannten
Befehl eine eigene Kennung statt E06. Diese Tabelle ist in sich stimmig. Sie ist
**im Code nicht vorhanden**: `VmError` kennt keine einzige dieser Kennungen.

---

## 3. Vorgeschlagene Festlegungen

**N-1 Breite und Interpretation.** 64 Bit, genau eine Interpretation: `i64` im
Zweierkomplement. Es gibt keinen zweiten, vorzeichenlosen Modus. Ein Wert ab `2^63`
ist negativ, nicht "groß".

**N-2 Überlauf.** Abbruch, nie Umlauf, nie Sättigung. Betroffen: `Add`, `Sub`, `Mul`,
`Neg`. Bereits umgesetzt; hier nur normativ festgeschrieben, damit es nicht
zurückgebaut wird.

**N-3 Division.** Ganzzahlig, Abbruch zur Null. `b == 0` ist ein Trap.
`i64::MIN / -1` ist ein Trap, weil das Ergebnis nicht darstellbar ist.

**N-4 Modulo.** Neuer Befehl, Rest mit dem Vorzeichen des Dividenden,
`r = a - (a / b) * b`. `b == 0` ist ein Trap. `i64::MIN % -1` ergibt `0` und ist
**kein** Trap, weil das Ergebnis darstellbar ist.

**N-5 Negation.** Neuer Befehl. `Neg(i64::MIN)` ist ein Trap.

**N-6 Vergleiche.** `Lt`, `Le`, `Gt`, `Ge` vorzeichenbehaftet. `Eq` und `Ne`
vergleichen Bitmuster; für sie ist die Interpretation ohne Bedeutung.

**N-7 Literale.** Neuer Befehl `PushI64` für negative Konstanten. `Push(u64)` bleibt
im Bitmuster unverändert; wegen N-1 wird ein Wert ab `2^63` als negativ gelesen.
Es gibt keine zwei Bedeutungen desselben Bits.

**N-8 Keine stillen Konvertierungen.** Kein implizites Erweitern zwischen Breiten,
kein Sättigungsmodus, keine Sonderregel je Vorzeichen, keine Ausnahme für
Konstanten. Ein Vertrag, der im Referenzweg abgelehnt wird, muss auf der Kette
denselben Fehler an derselben Stelle erzeugen.

---

## 4. Kennungen (Vorschlag zur Inventur)

Zwei getrennte Räume, damit ein Rücklauf und ein Abbruch nie verwechselt werden:

**Rücklaufcodes** (im Beleg, in `Reverted(u64)`): E01 bis E06 wie in ATC-BC-002,
unverändert. Kein neuer Code in diesem Raum.

**Abbruchkennungen** (kein Rücklauf, Programm ungültig oder Grenze verletzt):
Bereich `0x1000`, außerhalb des Rücklaufraums `0x0100..=0x01FF`.

| Kennung | Bedeutung | Rust-Variante |
|---|---|---|
| 0x1000 | Stapelunterschreitung | `StackUnderflow` |
| 0x1001 | Stapelgrenze | `StackLimitExceeded` |
| 0x1002 | Speichergrenze | `StorageLimitExceeded` |
| 0x1003 | Programm zu groß | `ProgramTooLarge` |
| 0x1004 | Sprungziel ungültig | `InvalidJump` |
| 0x1005 | Division durch Null | `DivisionByZero` |
| 0x1006 | Überlauf | `ArithmeticOverflow` |
| 0x1007 | Negation nicht darstellbar | neu (`NegationOverflow`) |
| 0x1008 | Gas erschöpft | `OutOfGas` |
| 0x1009 | Programm ungültig | `InvalidProgram` |
| 0x100A | Kontextfehler | `Context` |
| 0x100B | Bedingung fehlgeschlagen | `AssertFailed` |
| 0x100C | Rücklauf | `Reverted` |
| 0x100D | Rücklaufcode unzulässig | `InvalidRevertCode` |
| 0x100E | v2-Befehl in v1-Artefakt | `V2OpInV1` |
| 0x100F | unerreichbarer Code | `UnreachableCode` |

Hinweis: 0x100C und 0x100D beschreiben den Rücklauf als Ereignis, die konkrete
Ursache steht im Rücklaufcode E01 bis E06. Beide Angaben werden mitgeschrieben.

---

## 5. Folgen einer Ratifizierung

1. **Generation.** Neue Befehle ändern den ATCB-Vertrag. Vorschlag: Generation 3.
   Artefakte der Generation 1 und 2 behalten Semantik und Generation.
2. **Gastabelle.** Neue Tabellenkennung (`GAS_TABLE_V2`), Kosten für `Mod`, `Neg`,
   `PushI64`, `Le`, `Gt`, `Ge`, `Ne` eingetragen, nicht geschätzt.
3. **Verifier.** Typprüfung der neuen Befehle, unverändert fail-closed.
4. **Differentialtest.** Referenz und VM müssen für jeden Fall der Testmatrix
   dasselbe Ergebnis **und** denselben Zustand nach Rollback liefern.
5. **Divergenzmarker.** `atc_system::DIVERGENZEN` bleibt stehen, bis Punkt 4 für
   alle Fälle belegt ist, auch wenn die Befehle schon existieren.

---

## 6. Testmatrix

| Fall | Erwartung |
|---|---|
| `i64::MAX + 1` | Abbruch 0x1006, Zustand unverändert |
| `i64::MIN - 1` | Abbruch 0x1006 |
| `i64::MAX * 2` | Abbruch 0x1006 |
| `5 / 0` | Abbruch 0x1005 |
| `i64::MIN / -1` | Abbruch 0x1006 |
| `Neg(i64::MIN)` | Abbruch 0x1007 |
| `5 / 2`, `-5 / 2`, `5 / -2`, `-5 / -2` | 2, -2, -2, 2 |
| `5 % 2`, `-5 % 2`, `5 % -2`, `-5 % -2` | 1, -1, 1, -1 |
| `i64::MIN % -1` | 0, kein Abbruch |
| `0 - 1 < 1` | 1 |
| `-1 < 0` | 1 |
| `2^63 < 0` | 1 |
| `2^63 == -2^63` | 1 (gleiches Bitmuster) |
| gleiche Quelle in beiden Wegen | identisches Ergebnis und identischer Zustand |
| gleicher Abbruch in beiden Wegen | identische Kennung, identischer Zustand nach Rollback |

---

## 7. Offene Entscheidungen für den Owner

**O-1 Generation.** Neue Generation 3, oder Erweiterung von Generation 2 mit
Kennzeichen im Kopf? Empfehlung: Generation 3, weil alte Artefakte sonst ihre
Semantik ändern könnten.

**O-2 Befehle oder Lowering.** `Mod` und `Neg` als eigene Befehle, oder im Compiler
aus vorhandenen Befehlen zusammengesetzt? Empfehlung: eigene Befehle, weil eine
Zusammensetzung bei `i64::MIN` andere Fehlerstellen erzeugt als der Referenzweg.

**O-3 Kennungsraum.** Bereich `0x1000` für Abbruchkennungen wie vorgeschlagen, oder
ein anderer zusammenhängender Bereich? Die Entscheidung gehört in dieselbe Inventur
wie die übrigen Fehlerkennungen.

**O-4 `Push` und `PushI64`.** Reicht die Uminterpretation nach N-1, oder muss
`PushI64` zwingend eingeführt werden, damit Quelltext und Befehl eindeutig bleiben?
Empfehlung: `PushI64` einführen, `Push` unverändert lassen.

**O-5 Kennungen im Code.** Werden die E01-bis-E06-Codes aus ATC-BC-002 jetzt in
`VmError` und `ContextError` abgebildet, oder erst mit Generation 3? Ohne Abbildung
bleibt jeder Rücklauf im Beleg ununterscheidbar.

---

## 8. Was dieses Dokument nicht ist

Kein Implementierungsauftrag, keine Änderung an ATC-BC-001 oder ATC-BC-002, keine
Aussage über Gaspreise, keine Aussage über verschachtelte Aufrufe, keine Freigabe
für die Kette. Die Reihenfolge nach einer Ratifizierung bleibt: Generation,
Gastabelle, Befehle, Verifier, Differentialtest, erst dann Entfernen des
Divergenzmarkers.
