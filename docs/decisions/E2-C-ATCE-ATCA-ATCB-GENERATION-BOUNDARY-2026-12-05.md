# E2-C Amendment — ATCE / ATCA / ATCB generation and execution boundary

> Date: 2026-12-05  
> Status: PROPOSED — owner approval required before normative adoption or implementation release  
> Supersedes: conflicting clauses in `docs/audits/OPCODE-SSOT-E2-C-RESOLUTION-2026-11-13.md` (R3.3, R3.6, T3, T5 and the implied ATCB/ATCE hash equivalence)  
> Scope: E2-C-1 through E2-C-4; E2-D conformance corpus; E2-E evidence

## 1. Binding format ownership and nesting

The format layers are distinct and nested. They are not aliases and must not share a decoder or digest field.

```text
External system ingress
└── ATCE / 0x03 (outer transport / admission envelope)
    ├── generation = 1
    ├── payload_length (u32 BE)
    ├── payload = complete canonical ATCA v1 bytes
    │   └── ATCA v1 (compiler artifact + metadata + integrity)
    │       ├── canonical metadata / entry / function table
    │       ├── per-function ATCB v1 bytecode
    │       │   └── ATCB v1 (ATC-BC-001)
    │       └── artifact_hash (SHA-256 of ATCA canonical payload)
    └── envelope_hash (domain-separated SHA-256 over ATCE header + ATCA bytes)
```

### 1.1 ATCB — bytecode layer

- ATC-BC-001 remains the Generation-1 bytecode definition and its sole opcode authority.
- ATCB v1 uses the frozen geometry: `ATCB` magic, u16 BE format version = 1, u32 BE instruction count, then the closed BC-001 instruction stream.
- ATCB itself has no digest tail. Its bytes are integrity-bound by the containing ATCA artifact.
- BC-001's opcode values and operand encodings are never inferred from ATCE's generation byte alone; the validated ATCA/ATCB format chain determines the decoder.

### 1.2 ATCA — compiler artifact layer

- ATCA v1 remains the canonical compiler artifact format owned by `atclang/crates/atc-core/src/artifact.rs`.
- ATCA owns compiler metadata, capability declarations, entry function, function records, parameter/local counts, and embedded ATCB bytecode.
- ATCA `artifact_hash` is SHA-256 over the exact canonical ATCA payload, excluding the trailing 32-byte hash itself. It is not domain-separated in the current implementation.
- VM integration must consume a verified ATCA representation or a byte-for-byte, test-proven adapter. It must not recreate ATCA serialization or hashing in the VM.

### 1.3 ATCE — external envelope layer

ATCE remains the only externally accepted system-ingress container. Its existing v0x02 layout is incompatible with complete ATCA nesting and therefore must not be silently reinterpreted.

**Proposed ATCE v0x03 layout:**

| Offset | Width | Field | Encoding |
|---|---:|---|---|
| 0 | 4 | Magic `ATCE` | ASCII |
| 4 | 1 | Envelope version | `0x03` |
| 5 | 1 | Generation | `0x01` only for this release |
| 6 | 4 | Payload length | u32 BE |
| 10 | variable | Payload | complete canonical ATCA v1 bytes |
| tail | 32 | `envelope_hash` | SHA-256(domain || bytes[0..tail_start]) |

- Domain constant: `ATC-ENVELOPE-V3\0` (exact bytes, including the final NUL).
- The envelope hash authenticates the ATCE header and the complete ATCA byte sequence, including ATCA's own hash tail.
- ATCA's hash authenticates its canonical metadata/function/bytecode payload. The two hashes have different inputs, layers, and failure codes.
- Parser order: bounded length → magic → envelope version → generation → payload length/bounds → ATCA structural parse and ATCB validation → ATCA hash verification → ATCE envelope hash verification → execution admission.
- No execution or state mutation occurs before every parse, hash, signature/admission and semantic verification gate succeeds.
- ATCE v0x02 is a legacy candidate format. It must not be treated as ATCE v0x03, nor accepted as a Generation-1 deployment after this migration. Any legacy migration is a separate explicit offline tool and never an implicit ingress fallback.

## 2. Generation mapping

| ATCE generation | Inner artifact | Opcode authority | Deployment status |
|---|---|---|---|
| 1 | ATCA v1 containing ATCB v1 | ATC-BC-001 | Only permitted deployment generation after implementation and approval gates |
| 2 | No accepted ATCA mapping yet | ATC-BC-002 candidate only | Disabled at ingress and deployment until ratified and separately versioned |

- Generation 1 means ATC-BC-001, without exception.
- Generation 2 is not a fallback, alias, or alternate interpretation of Generation 1.
- Until BC-002 is ratified in `atc-standards` and an artifact/container mapping is approved, ATCE generation 2 is rejected before opcode decoding.
- A candidate implementation or unit test for Generation 2 does not grant deployment permission or normative status.

## 3. Generation-1 execution mapping — typed, lossless, no BC-002 coercion

The current VM `Op` enum is a BC-002 candidate instruction model. It is not a valid intermediate representation for BC-001. Generation 1 therefore receives a separate typed instruction representation, e.g. `Bc001Instruction`, and a separate verifier/interpreter path. No BC-001 instruction is translated into `Vec<Op>`.

The mapping is one-to-one and preserves operand type and control-flow meaning:

| BC-001 opcode | Typed VM instruction | Required execution semantics |
|---|---|---|
| `0x01 ConstI64(i64 BE)` | `ConstI64(i64)` | signed 64-bit two's-complement value |
| `0x02 LoadLocal(u16 BE)` | `LoadLocal(u16)` | read current function frame local |
| `0x03 StoreLocal(u16 BE)` | `StoreLocal(u16)` | write current function frame local |
| `0x10 Add` | `AddChecked` | checked signed i64; overflow traps |
| `0x11 Sub` | `SubChecked` | checked signed i64; overflow traps |
| `0x12 Mul` | `MulChecked` | checked signed i64; overflow traps |
| `0x13 Div` | `DivChecked` | signed division; zero and MIN/-1 overflow trap |
| `0x14 Neg` | `NegChecked` | signed negation; MIN overflow traps |
| `0x15 Eq` | `EqI64` | signed-value equality |
| `0x16 Ne` | `NeI64` | signed-value inequality |
| `0x17 Lt` | `LtI64` | signed comparison |
| `0x18 Gt` | `GtI64` | signed comparison |
| `0x19 Le` | `LeI64` | signed comparison |
| `0x1A Ge` | `GeI64` | signed comparison |
| `0x20 Call(function:u16 BE, argc:u16 BE)` | `CallFunction` | resolve ATCA function index; validate argc; create bounded call frame |
| `0x21 Return` | `Return` | return from current frame under the specified return-stack contract |
| `0x30 Jump(i16 BE)` | `JumpRelative(i16)` | signed PC-relative target, based on the next instruction |
| `0x31 JumpIfFalse(i16 BE)` | `JumpIfFalseRelative(i16)` | consume boolean condition and branch relative to next instruction |
| `0x40 Pop` | `Pop` | remove one stack value |

Implementation constraints:

1. Preserve signed `i64` values end-to-end. A `u64` reinterpretation is not an execution model.
2. Keep Generation-1 operand decoding Big-Endian and Generation-2 candidate decoding isolated as Little-Endian.
3. Validate local indices against the current ATCA function's `local_count`; validate function indices and argument counts against ATCA metadata.
4. Validate relative jump arithmetic for overflow and in-function bounds before execution.
5. Define and test call-frame, argument, return-value, stack, recursion/depth, and gas semantics before enabling calls in consensus execution. If any required semantic is not yet specified, reject the affected instruction/program before state mutation; do not approximate.
6. Keep the existing BC-002 `Op` and interpreter separate. Do not map BC-001 `Return` to `Halt`, signed comparisons to unsigned comparisons, or checked arithmetic to wrapping arithmetic.
7. The existing compiler backend's known semantic divergences (checked i64 vs wrapping u64, signed vs unsigned comparison, unsupported calls) remain explicit blockers; they are not resolved by parser work.

## 4. Decoder and corpus contract

Rust production decoder, Python reference decoder, and test corpus must implement the same externally observable contract:

- Decode the outer ATCE v0x03 envelope first.
- Validate and decode the complete ATCA v1 payload using the canonical ATCA field layout and embedded ATCB v1 parser rules.
- Return a generation-tagged typed result, not a flattened `Vec<Op>`. The conceptual result is `DecodedArtifact::Generation1(VerifiedAtcaV1)`; a future Generation-2 result requires its own approved type and schema.
- The Python decoder is an independent reference implementation, not a runtime dependency and not an alternate authority.
- One shared, versioned corpus contains positive vectors and negative vectors for each layer: ATCE framing, ATCA framing/hash, ATCB header/opcodes/operands, generation gating, metadata bounds, function/local/call validation, control flow, and trailing/truncated bytes.
- Each vector records input bytes, expected typed result or stable error code, byte offset, and the layer that owns the failure.
- Differential tests compare Rust and Python on every corpus vector. Tests must include opcode-byte overlaps across tables and prove that the selected generation's table controls interpretation; overlap alone is not an error.
- No decoder may execute partially decoded instructions or return a trusted artifact before all structural and integrity checks succeed.

## 5. Corrections to the previous E2-C decision

The following earlier rules are superseded:

- R3.3: remove the assertion that shared numeric opcode values are inherently invalid in the other generation. A byte is interpreted only by the already validated generation-specific format; E-011 applies only when the opcode is undefined in that selected table.
- R3.6/T5: replace raw ATCB-header cross-parsing tests with container-family tests: ATCE v0x03 must contain a complete ATCA v1 payload; ATCA must contain canonical ATCB v1; wrong magic/version/layer is rejected at that layer.
- T3: replace “seven common bytes must be rejected” with paired semantic vectors proving that the same numeric byte is decoded differently only under different explicitly selected format generations, and that no fallback occurs.
- T5: test ATCE/ATCA/ATCB layer mismatch and malformed nesting, not byte-level equivalence between unrelated headers.
- Any statement that the current VM's ATCB hash-tail schema is ATC-BC-001 is withdrawn. It is a legacy candidate schema and must be versioned/migrated separately.

## 6. Required implementation sequence and gates

| Step | Work | Acceptance evidence |
|---|---|---|
| E2-C-0 | Owner approval of this amendment; approve ATCE v0x03 and generation mapping | explicit approval record; standards change request if required |
| E2-C-1 | Keep ATCLang ATCA/ATCB implementation canonical; publish machine-readable fixtures/schema without duplicating authority | exact source/blob SHA; drift test |
| E2-C-2 | Implement typed Generation-1 decode and VM representation; keep BC-002 path isolated and disabled at ingress | Rust tests + Python differential corpus, all exact-head |
| E2-C-3 | Implement/verify Generation-1 execution semantics, including frames, signed checked arithmetic and control flow | interpreter tests, semantic differential tests against ATCLang reference |
| E2-C-4 | Implement ATCE v0x03 wrapper over complete ATCA bytes; reject v0x02 and Generation 2 at ingress | envelope/ATCA/ATCB nested tests, negative tests, deployment integration tests |
| E2-E | Run CI and record exact SHA, Actions run/job/step/log, artifact SHA-256 | CI_VERIFIED only with current exact-head evidence; VERIFIED only after full end-to-end acceptance |

No code implementation may begin until E2-C-0 is approved. A parser-only change cannot close E2-C-2 while the typed VM representation and execution contract are absent.

## 7. Current blockers and status

- SCR-0129 remains PENDING_OWNER_APPROVAL; ATC-BC-001 pointer is FROZEN / NOT VERIFIED.
- ATC-BC-002 remains a candidate and is not deployable.
- ATCE v0x03 and its ATCA nesting are proposed here and require explicit owner approval.
- The current VM's `Vec<Op>` representation cannot faithfully express BC-001.
- The existing backend documents unresolved signedness, overflow and call semantics.
- No implementation, test, or CI status is upgraded by this amendment.

**Current status: BLOCKED — decision amendment proposed; implementation not started.**
