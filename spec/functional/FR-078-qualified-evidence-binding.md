---
id: FR-078
title: "Qualified retained evidence in coverage and trace"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-050"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-053"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-077"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-007"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-116"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-093"
    type: "requires"
---

# FR-078: Qualified retained evidence in coverage and trace

## Description

When a caller supplies retained verification evidence, Quire shall qualify its
binding to the selected declaration before granting coverage credit. A performed
Inspection, Analysis, shell or Makefile gate, or Rust doctest can carry evidence
without being a source-symbol declaration. A citation, method name, suite
registration, or schema-valid Inspections table is not a passing execution or a
performed inspection.

This is an additional evidence channel, not a change to the source-marker
grammar. [FR-050](./FR-050-declarative-coverage-computation.md) remains the owner of
coverage reconciliation and the `no_source_symbol` status classification.
[FR-053](./FR-053-obligation-record.md) owns the selected criterion population;
this feature shall not derive a second census from Markdown.
[FR-077](./FR-077-trace-search-index.md) continues to distinguish source claims
from citations. Qualified record claims retain their own origin and provenance;
they do not impersonate Rust, Python, or TypeScript symbols.

## Inputs and public boundary

The supported boundary is a Rust library API, not a new CLI flag or a new
retained-record format. The planned public `quoin_quire::evidence::qualify` entry
point, hosted as specified below, SHALL accept exactly the inputs in the
following table and no others. Store inputs come from the shared Quoin store
through its existing read APIs. Every other qualification input is a
**host-admitted** input that the store does not hold. Each row is a semantic
member of the Quoin-owned typed qualification input that Quoin FR-116 specifies;
this specification adds no `RunRecord` field, retained-record wire schema or
JSON envelope.

| Input | Type and source | Admitted by |
|-------|-----------------|-------------|
| Selection and requested targets | Borrowed owner-issued `SelectedInventory` and the exact requested targets within it, each carrying its `CriterionIdentity`, origin and declared method | FR-053 owner inventory read; the host names the requested targets |
| Source context | Actual selected source HEAD and repository/selection context for this call | The host, from the checkout it selected |
| Original audit premises | The original Quoin `AuditInput` with its retained `RunRecord`, `Binding` observations, `MethodCatalog` and original record/run/entry locators | Quoin store read boundary (FR-030); no admission beyond the store's own |
| Producer definition | The Quoin-owner-approved producer definition identity and version for the requested method/act-kind pair, including its required acts, result semantics, target scope, tool/configuration premises, required CI or permitted manual association, and its time validity rule | Approved by the Quoin owner; the host supplies the definition reference |
| Bounded reliance | The original FR-093 bounded-reliance decision and its current observation for the exact intended downstream use | Owned by the FR-093 accountable owner; the host supplies the decision reference |
| Actor authority | The performer or accountable attester identity, its owner-authorized scope for the requested obligation/method, and the host's authority-admission reference | The host, against the owner-authorized scope for the requested obligation and method |
| Performed-act observation | The completed act, its original result, performed-at time, examined material/scope, required invocation identities and their results, correlated with the selected record and entry | The host: for a CI act, read live from the host-configured CI provider's authenticated API by run/attempt/job identity; for a manual act, read from the retained per-target attestation at the host-configured retention location |
| Performed source revision | The source revision the act actually examined or executed, as carried by the performed-act observation | The host, with the performed-act observation |
| Tool and configuration context | The actual producer, exact tool version, adapter when used, and effective non-secret configuration facts (configuration reference, arguments, feature selections, relevant environment facts); for a manual act, the procedure and recording tool/version | The host, with the performed-act observation |
| Execution association | Either the exact CI system/project/run/attempt/job and workflow/step or invocation association, or a manual association with the accountable per-target attestation and the explicit reason CI is not applicable | The host, by the admission mechanism specified below |
| Observation time and current context | The caller-supplied observation time, the current owner decision/context and the newest selected store observations needed to detect invalidation, supersession, absence or conflicting reads | The host supplies the time; store observations come from the store read boundary |

Two host inputs configure admission itself and are not members of the table
above or of the producer definition: the **CI provider identity** whose
authenticated API the host reads, and the **manual-attestation retention
location** from which it reads attestations. Both are configured on the host
that calls `qualify` and are recorded in each admission reference that uses
them.

Each host-admitted member enters the Quoin typed input as one of three
distinguishable states: **admitted** (with its admission reference naming the
admitting host, the mechanism used and the authority relied on), **transcribed**
(a value copied from a record or a caller, with no admission), or **unobserved**.
Only an admitted member can satisfy a positive premise. A transcribed or
unobserved member yields `unevaluated` for the premise it would answer; a
transcribed value that matches the expected value grants nothing. The admission
reference is retained into the decision and the report.

The **host** is the process that calls `qualify`. It performs admission in the
same run, immediately before the call; `qualify`, the FR-116 qualifier and Quire
coverage/trace never read a clock, the network, a CI service or the filesystem
to admit an observation. Admission identifies its source but does not
authenticate external truth beyond the mechanism below; that residual reliance
stays bounded by FR-093 and is exposed in the decision.

The admission mechanism is:

- **CI observations.** The host admits a CI observation from either of two
  sources, and from no other:
  - a **live read** of the CI provider's own record of the run, by its
    run/attempt/job identity, at qualification time through the authenticated
    API of the CI provider configured on the host; or
  - a **verified execution attestation**: an in-toto statement signed by the
    producing job through the CI provider's workload identity and Sigstore,
    which the host verifies against the repository's workflow-identity policy
    on its protected base branch. Run, attempt, commit and event come from the
    signing certificate; job and invocation results come from the signed
    predicate. The attestation does not state how the run concluded, which run
    owns an artifact or who dispatched it; those members are admitted only by
    a live read.
  The admission reference records the configured provider identity, the
  mechanism, the run/attempt/job identity and the read or verification time. A
  stored, cached or copied CI record that no signature verifies, including one
  retained beside the run record or in a fixture, is **transcribed** and grants
  nothing, as is a bundle the verifier refuses. When the host cannot verify the
  attestation, or cannot reach or authenticate to the provider for a member
  that needs a live read, every premise that depends on it is `unevaluated`; it
  never passes.
- **Manual attestations.** The host admits a manual observation (an
  Inspection, a permitted manual Analysis or a waiver) only from a retained
  per-target record introduced by a signed commit whose signature verifies and
  whose signer maps to a principal in the allowed-signers file on the
  repository's protected base branch; the admission reference records the
  record and that commit. The attester's authority is evaluated as the
  actor-authority premise under the Quoin owner's authority rule. An unsigned
  or untrusted record, or one without its target, is not admitted and leaves
  the premise `unevaluated`. An admitted attestation whose attester's evaluated
  authority excludes the target, method or use is `qualification-rejected`.

The roles are:

- For the IR-1006 acceptance fixtures, the host is the IR-1006 acceptance
  harness that runs the named Rust path. Positive fixtures SHALL use observations
  of acts that were actually performed, admitted by the mechanism above. The
  harness SHALL NOT admit observations it authored for a positive case. A
  positive partition that needs a CI association is **executed only with an
  admitted CI observation** (a live read or a verified execution attestation).
  A run without one leaves that partition **not executed**: the test reports it
  as not run or failed, never as passed or silently skipped, and the positive
  qualification is not verified by that run. The `unevaluated` outcome of an
  unreachable provider or refused attestation is a separate refusal partition
  and verifies only that outcome. Refusal and negative fixtures supply
  transcribed, unobserved or mismatched members, need no network, and run
  everywhere.
- For the RT strict-coverage consumer (IR-499), the host is the RT strict-coverage
  gate invocation. It admits the observations of RT's own CI runs and RT's
  retained manual attestations by the same rules and passes them to `qualify`;
  it consumes the resulting report and strict decision without re-deriving any
  premise.

The Quoin bridge SHALL invoke its same-workspace `quoin_auditor::audit::audit`
over the original audit premises itself; it SHALL NOT accept a precomputed
`AuditReport`, a caller's `healthy` flag, or an unaudited pass list as a
substitute. The bridge SHALL check that the audit obligations and HEAD are the
supplied owner selection and actual HEAD, rather than accepting a relabeled
selection. Non-criterion test-case targets use the existing declared
target/reference rules in the same corpus; no private criterion census is
permitted.

`qualify` SHALL return an immutable, privately constructed Quoin bridge view containing
accepted claims and all non-qualified outcomes. It borrows original owner records
and identities; it is not a store, producer record schema, or caller-constructible
proof token. The bridge SHALL supply the view's owner-neutral backing projection to Quire's
`coverage::compute_with_evidence`, alongside its existing `coverage::compute`
corpus/registry/graph/root inputs, for reconciliation in the existing algorithm.
Quire's `evidence::trace` SHALL query that same backing projection beside the
existing source trace result: forward queries use
the exact selected target, inverse queries use the retained owner record/run
locator. A source file/symbol query keeps its existing source meaning; it SHALL
NOT manufacture a source identity for a retained record.

`evidence::strict_decision` SHALL take the report, the host's declared-input
errors and the host's `WaiverPolicy` (`Reject`, the default, or `Accept`), and
SHALL return either success or rejection with the complete ordered reason list
specified below. The executable acceptance host,
which is the host that calls `qualify` under the host roles above, SHALL map success to process exit 0 and rejection to exit 1, print the full report
before exit, and print the cause codes with selected target/record locators on
stderr. `coverage::compute_with_evidence`, `evidence::trace` and
`evidence::strict_decision` are Quire's public entry points;
`examples/retained_evidence.rs` is a host over them. The existing no-evidence
Rust entry points and CLI invocations stay unchanged. Installed `quire coverage` does
not accept retained input; a future CLI flag/binding needs its owning surface's
specification.
The producer-facing example and IR-1006 fixtures SHALL use the named Rust path,
including its strict decision, rather than a private fixture-only adapter.

### Host, dependency direction and synchronized adoption

The superseded direct `quire_rs::evidence::qualify` design would introduce a
**mutual repository dependency**: quire-rs would pin Quoin's auditor while
Quoin's `quoin-quire` already pins quire-rs. Although `quoin-auditor` does not
itself depend on `quoin-quire` and therefore does not create that crate cycle,
this reverse repository pin is not the selected design.

The proposed follow-on host is Quoin's existing `quoin-quire` crate, module
`evidence`, behind a **new optional `qualified-evidence` feature, default off**.
That feature SHALL use `quoin-auditor` from the same Quoin workspace revision;
the FR-116 qualifier lives in the `quoin-auditor` crate.
Quire core SHALL own only the owner-neutral explicit backing input and its
existing reconciliation/trace/report logic; it SHALL NOT depend on Quoin or
re-export its auditor types. The bridge's privately constructed qualified view
and owner-approved projection are the supported qualification path; Quire's
low-level backing data alone is not a qualification certificate. This host and
feature are planned Quoin-owner work, not an existing public API, and the
evidence-gate apparatus intake does not supply them. No reverse pin, new store,
publication or release is authorized by this placement.

Adoption SHALL proceed in one direction: first merge the reviewed Quire engine
owner-neutral backing input, then have `quire-cli` and Quoin's `quoin-quire`
separately adopt **the same immutable reviewed published engine revision and
its exact package version** in their manifests and owner lockfiles. Before any
qualification claim, verify both resolved dependency graphs against those
manifest pins and each other; equal package versions alone are insufficient.
There SHALL be no reciprocal exact-Git-SHA cycle, copied version ledger or
assumed parity. A later engine change repeats the paired adoption/verification;
publication, tagging or release still requires Peter's first-hand instruction.

[Quoin FR-116](ix://agent-ix/quoin/FR-116), a draft owner contract with
implementation planned, specifies the positive owner qualification premises.
Its specification does not publish the qualifier, the `quoin-quire` bridge, or a
passing retained record. Engine adoption and owner qualification remain separate
implementation changes.

### Owner inventory to audit obligations

The bridge SHALL construct `AuditInput.obligations` from the supplied
`SelectedInventory` entries, using each borrowed `entry.obligation()` and the
existing Quoin projection semantics. It SHALL preserve exactly `id`, `statement`,
`method`, `criticality`, `parameters` and `target_ids`; empty
`parameters` and `target_ids` become `None` on the Quoin reader, as the existing
projection specifies. It SHALL NOT reparse documents, render IDs, or substitute legacy `derive` output for the selected entries.

The current `quoin-core::ops::quire::obligation` converter is **private**, and
core already depends on `quoin-quire`. The bridge SHALL NOT call or depend on
core. One owner-approved shared/extracted bridge adapter SHALL reuse those exact
projection semantics, with core delegating to that adapter rather than keeping
a copied converter. This specifies the required ownership/refactor, not an
invented existing public converter name.

Because `quoin_quire_types::Obligation` omits source/document/origin/selection,
the bridge SHALL retain a borrowed side index from each projected audit entry to
its original owner `CriterionEntry`/`CriterionIdentity`. It SHALL preserve
`AuthoredRow`, `RenderedRow` and `CombinatorialTable` and the captured selection
equality basis when mapping audit decisions back. It SHALL reject duplicate or
ambiguous flat IDs and any supplied-inventory/audit-obligation mismatch rather
than collapse distinct owner identities, pick the first match, or claim a fresh
Complete selection. A non-Complete inventory keeps its original causes and the
already specified strict rejection. Neither the reader projection nor the side
index is a parallel inventory census or retained evidence store.

### Owner qualification premises

The term **producer definition** has the meaning specified by Quoin FR-116: an
owner-approved definition identity/version describing the allowed
declared-method/act-kind pair, required verification acts, required result
semantics, permitted target scope, actual tool/configuration premises and
required CI or permitted manual association, with any owner-required time
validity rule. Its method vocabulary comes from the Quoin `MethodCatalog`; this
does not authorize Quire to add fields to that catalog. Current `RunRecord`
fields alone do not establish those premises. A Quire-local `RunEntry.config`
map, suite name, arbitrary key, or assertion that an audit is healthy SHALL NOT
substitute for a Quoin qualification decision.

`qualify` SHALL run the Quoin FR-116 qualifier itself, from the `quoin-auditor`
crate at the same Quoin workspace revision as the bridge and behind the same `qualified-evidence`
feature, over the original audit result and the admitted inputs above. Callers
supply admitted premises only. `qualify` SHALL NOT accept a caller-supplied
qualification decision, positive-decision value, per-premise verdict or
precomputed cause list, and SHALL NOT expose a public constructor for one; it
SHALL NOT reproduce Quoin's checker in the bridge or in Quire, or infer a
missing premise. A premise the qualifier cannot evaluate remains `unevaluated`
and SHALL NOT create a positive binding. The qualifier is pure over its supplied
inputs, as FR-116 requires.

## Outputs and reconciliation

The report SHALL retain each qualified record-to-declaration claim with the
following fields, taken from the FR-116 positive decision without
reinterpretation:

| Field | Content |
|-------|---------|
| Record locators | Original record, run and entry locators from the owner read boundary |
| Target identity | Exact owner `CriterionIdentity`, origin and captured selection equality basis |
| Method and act kind | The authored declared method and the performed act kind |
| Producer definition | Producer-definition identity and version |
| Bounded reliance | FR-093 bounded-reliance decision reference and the permitted use relied on |
| Actor and authority | Performer or attester identity and its authority-admission reference |
| Source revisions | Performed source revision and the selected source HEAD it was compared with |
| Tool and configuration | Actual tool, version, adapter when used, and effective configuration reference |
| Execution association | CI system/project/run/attempt/job and workflow/step or invocation association, or the manual attestation reference with its CI-not-applicable reason |
| Freshness basis | Observation time and the owner validity/supersession basis evaluated |
| Admission references | The admission reference of every admitted member the decision relied on |

Quire core carries these fields as owner-neutral values supplied by the bridge
projection: it serializes, orders and compares them for identity, and does not
interpret them or depend on Quoin types. `record_binders`, `evidence::trace` and
the strict decision expose this same field set; the RT strict-coverage consumer
reads it from `record_binders` and trace and from `evidence_results` for
non-qualified acts. The report SHALL expose every rejected or unanswered requested
verification act in `evidence_results`, with its target, available record locator,
originating owner cause and the stable cause category below. An absent requested
record has a target and `absent` cause without an invented record locator.
Multiple causes SHALL remain visible; a summarized strict failure SHALL NOT
collapse failed, stale, waived and absent into one unnamed unbacked outcome.

FR-050's `coverage_matrix` is amended as follows, including for methods in
`no_source_symbol`:

- `binders` remains the source-declaration-site list, unchanged in meaning.
  Accepted records appear in a separate `record_binders` list carrying the
  qualified claim with every field of the claim table above; rejected records
  never enter this list. Neither source binder nor fake `SymbolGraph.verifies`
  entries are generated for records. In evidence mode, a criterion with no
  accepted records has an empty `record_binders` list, not an absent one.
- A criterion with one or more accepted record binders has computed status
  `qualified-record`, taking precedence over `method-without-symbol` and the
  three source-tag statuses. Without an accepted record binder, FR-050's
  existing four-way static status rule is unchanged. Existing source binders
  remain visible even when `qualified-record` wins; a rejected run does not
  delete them or relabel the declaration as having no source symbol.
- Exact accepted backing participates in the existing own-obligation-ID
  reconciliation. The qualified target is counted backed, its otherwise
  unbacked reference row leaves `unbacked_rows`, and an otherwise applicable
  `status_lies` or `no_symbol_rows` entry leaves that list. It cannot discharge
  a sibling through a shared test-case reference. An unqualified no-symbol row
  stays in `unbacked_rows` and `no_symbol_rows`, not `status_lies`, as before.
- Evidence-mode matrix rows use the owner-selected inventory population and
  identity, including unmapped rows; partial enumeration is labeled incomplete.
  The additive record fields and global evidence results are omitted on the
  legacy no-evidence path. Explicit evidence mode with zero records is different
  from not opting in: requested records are absent, and inventory completeness
  must still be evaluated. An explicitly empty request list does not silently
  exempt existing unbacked rows or bypass the owner's selection validation.

These are explicit amendments to FR-050-AC-16 and AC-47..49, not post-processing
of its report. Matrix status reports backing origin, not a replacement for the
per-act outcome or strict verdict. A source-tagged criterion can therefore retain
its static status while an explicitly requested failed run rejects strict mode.

## Behavior and strict decisions

When a retained entry passes the shared owner's audit and every required owner
qualification premise is positively evaluated, Quire SHALL bind it only to the
exact declaration named within the selected corpus. Analysis SHALL remain
Analysis, including a gate obligation requiring both warnings-denied Clippy
lanes and their CI association. Quire SHALL NOT invent a method, infer a missing
kind, or weaken the act to a convenient subcheck.

If an evidence request has a failed, errored, skipped, stale, missing or
unevaluated result, then Quire SHALL retain its distinct cause and SHALL NOT
accept it as passing backing. A claim whose target also has such a result, at
any record locator, SHALL be refused as `record-conflict`. Newer failed/error
runs SHALL revoke older record bindings under owner audit/freshness precedence
without deleting genuine source claims. If multiple causes apply, Quire SHALL retain all causes in stable order
rather than choose whichever record was traversed first.

The following table defines strict behavior for the opted-in evidence path.
All rejecting categories yield exit 1 through the named acceptance host, with
different machine-readable reason codes and their original owner details. They
do not require a separate process exit number per category. A successful result
requires no rejection reason and all inherited FR-050 strict premises to pass.

| Situation | Report / strict reason | Strict result |
|-----------|------------------------|---------------|
| Qualified passing act | Accepted claim and original passing outcome | No evidence rejection; inherited strict checks still apply |
| Producer verification failed | `failed`, with original outcome | Reject |
| Producer errored | `errored`, with original outcome | Reject |
| Producer skipped | `skipped`, with original outcome; never a waiver alias | Reject |
| Expired or invalidated owner context, or reliance superseded by newer selected evidence | `stale`, with owner freshness detail; a superseding failed/errored outcome also stays visible | Reject |
| Performed source revision differs from the selected source HEAD/context | `wrong-revision` | Reject |
| Audit, record association or owner context belongs to a different selected corpus | `selection-mismatch` | Reject |
| Required requested record or required act result is absent | `absent`, without invented record locator or producer outcome | Reject |
| Required premise or authoritative observation unavailable, transcribed or not evaluated, including a missing performed revision, missing actor authority, missing correlation, missing manual attestation or missing CI-not-applicable reason, and an unknown owner contract | `unevaluated`, naming the unanswered premise | Reject |
| An evaluated premise refuses: method/act-kind pairing or unknown/incompatible method; actor authority that excludes the target, method or use; bounded use under FR-093 that does not permit the requested decision or excludes a required act or target; producer definition or unsupported qualification version; tool/version, adapter or effective configuration; CI association that mismatches the required run/attempt/job/workflow/invocation, or a manual association where the definition requires CI | `qualification-rejected`, retaining each owner subtype and premise | Reject |
| Missing, unknown, ambiguous target or conflicting record | `invalid-target`, `ambiguous-target`, or `record-conflict` respectively | Reject |
| Invalid, partial or non-Complete selected inventory | `inventory-incomplete`, with original typed causes and partial rows | Reject, even if every emitted row has backing |
| Owner-recognized waiver for the exact selected target | `waived`, with its approval reference in the detail | Reject under `WaiverPolicy::Reject`; under `Accept`, neither this cause nor the unbacked row at its exact target rejects |
| `waived` result naming no target, or a target the selection does not hold | The lookup cause (`invalid-target`, `selection-mismatch` or `ambiguous-target`), keeping the detail | Reject under either policy |
| Unsigned, untrusted or otherwise unadmitted waiver | `unevaluated`, naming the unanswered premise | Reject under either policy |

A waiver is a named person's decision with an approval reference, admitted by
the manual-attestation mechanism above (owner ruling, option A, also recorded
in Quoin FR-153 and FR-184). It is not proof that a verification act passed. A
`waived` result adds no claim and no record binder, changes no backed total or
matrix status, and leaves its row in `unbacked_rows`, marked `waived`. Strict
fails by default. `WaiverPolicy::Accept` removes only the `waived` causes and
the unbacked rows at their exact targets from the verdict: every other cause,
every sibling row, a status lie on the waived row itself, and every other
inherited premise still reject. The report is identical under both policies.

Non-Complete inventory is an explicit new strict rejection premise **only for the
opted-in evidence path**. It augments the inherited FR-050 zero-target,
unbacked-row, contradicted-status, unread-document, unread-source and declared-input evaluation premises. Legacy
calls with no evidence mode retain their existing report and strict behavior;
this feature SHALL NOT introduce an inventory scan/trigger on that path. Qualified
records SHALL NOT erase inventory errors, unknown criteria, or unmapped selected
criteria. Identity changes SHALL be checked through the owner's captured selection
equality basis and freshness rules again.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-078-CON-1 | Quire shall reuse the shared Quoin record, audit, provenance, and method contracts without a parallel evidence store or copied contract schema. | Architecture | Inspection |
| FR-078-CON-2 | Coverage and trace shall inspect retained inputs without executing a gate, invoking inspected code, contacting a service, or publishing an artifact. | Boundary | Test |
| FR-078-CON-3 | The qualified channel shall preserve source-symbol backing, own-obligation-ID reference rules, and the classification-only meaning of `no_source_symbol`. | Compatibility | Test |
| FR-078-CON-4 | Identical evidence, selection, source and qualification inputs SHALL produce byte-identical claims, cause lists and strict reasons, ordered by selected declaration/document/origin and then owner record/run locator and cause code, independent of supplied record order. | Determinism | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-078-AC-1 | A record claim for a selected criterion declared Inspection backs exactly that criterion without a source symbol, retaining its record, run and entry locators, method, actor and provenance references; a sibling criterion stays unbacked. | Test |
| FR-078-AC-2 | A record claim for a criterion declared Analysis retains the method Analysis. A claim whose projected method differs from the selected declaration is `qualification-rejected` and adds no backing, and a non-passing result with no claim leaves the criterion unbacked under its cause. | Test |
| FR-078-AC-3 | A record claim on an exact declared gate target backs only that target, not the criterion it traces to or a sibling target; a gate projected as a non-passing result with no claim (failed, wrong revision or rejected qualification) adds no backing and rejects strict under that cause. | Test |
| FR-078-AC-4 | A record claim for a `compile_fail` doctest act binds its criterion with the declared method preserved and no source symbol; a skipped, absent, failed or errored act projected with no claim stays non-passing under its own cause. | Test |
| FR-078-AC-5 | Every declaration-only or citation-only control in the Verification Plan remains unbacked when no qualified performed record exists for its target. | Test |
| FR-078-AC-6 | Each non-passing requested act retains its originating cause category from the strict-decision table in both the report and strict rejection reasons; failed, errored, skipped, absent and unevaluated are not collapsed. | Test |
| FR-078-AC-7 | A projected qualification-premise result (`unevaluated`, `qualification-rejected`, `wrong-revision` or `selection-mismatch`) adds no record backing and keeps its cause and premise detail in the report and the strict rejection; a claim sharing its target, at any record locator, is refused as `record-conflict` rather than credited. | Test |
| FR-078-AC-8 | A `waived` result for an exact selected target is reported as its own cause, adds no claim and changes no backed total or matrix status; strict rejects it under `WaiverPolicy::Reject`, and under `Accept` neither it nor the unbacked row at its exact target rejects, while every other cause, sibling row and status lie still does. A claim beside a `waived` result for its target is refused only when both share a record locator. A `waived` result naming no selected target takes the lookup cause and rejects under either policy. | Test |
| FR-078-AC-9 | Exact owner target lookup refuses each missing, foreign, unknown or ambiguous identity with its corresponding cause; it never selects a sibling or the first duplicate. A declared target backs or waives a reference row only when its declaration reads the column that gives the row its id. | Test |
| FR-078-AC-10 | Repeated identical owner record identities contribute once; conflicting content or qualification premises for one identity produce a deterministic conflict without choosing a winner by traversal order. | Test |
| FR-078-AC-11 | When the projection carries a claim and any non-passing result other than `waived` for the same target, at any record locator or none, the claim is refused as `record-conflict`, both causes stay visible and the criterion is unbacked; reordering the supplied results produces the identical report. Which run is newer is the Quoin owner's audit and freshness decision, not Quire's. | Test |
| FR-078-AC-12 | Without opting into evidence mode, existing source-backed results, report omission/serialization and strict behavior are unchanged; an explicit empty evidence input is evaluated as specified above and never removes a genuine source-symbol claim or promotes a citation. | Test |
| FR-078-AC-13 | `no_source_symbol` remains a classification: an unqualified exempt row stays in `unbacked_rows` and `no_symbol_rows`, while an otherwise unbacked complete non-exempt row stays in `status_lies`; qualified backing changes only the exact target's membership and matrix representation specified above. | Test |
| FR-078-AC-14 | Forward and inverse trace lookup expose the same qualified record claims and provenance separately from source-symbol claims and citations; a plain occurrence of the same ID remains a citation. | Test |
| FR-078-AC-15 | Every criterion binding uses the borrowed owner inventory identity without a private census; `AuthoredRow`, `RenderedRow` (rendered ID and ordinal) and `CombinatorialTable` (rendered whole-table ID) retain their distinct origins and captured selection equality basis, including for unmapped criteria. | Test |
| FR-078-AC-16 | On the opted-in evidence path, a partial, invalid or non-Complete owner inventory yields `inventory-incomplete` in the report and strict rejection reasons while retaining typed causes and partial rows, even when every observed row is backed; legacy no-evidence behavior is unchanged. | Test |
| FR-078-AC-17 | `examples/retained_evidence.rs` is an executable host for the backing-projection-to-coverage path: it prints the full report, maps the strict decision to exit 0 or 1, prints cause codes with target and record locators on stderr, and has a failing control; it needs no source tag or delivery-status change. | Test |
| FR-078-AC-18 | Before/after acceptance fixtures exercise an Inspection-only RT criterion, the TC-198/TC-199 executed-gate boundary, and the FR-003-AC-2 doctest boundary or equivalent source-free fixtures. Their strict outcomes and row-level changes are recorded without claiming all RT or IR gaps resolved. | Test |
| FR-078-AC-19 | A claim naming a method other than the criterion's declared one, including an unknown method or a method for a criterion that declares none, is `qualification-rejected`; the bridge's `unevaluated` or `qualification-rejected` result for a missing catalog or provenance or an unsupported owner version adds no backing and rejects strict. | Test |
| FR-078-AC-20 | Reading coverage and trace over retained evidence causes no gate/code execution, network/service access, evidence-store mutation, or publication; malformed retained inputs cannot execute commands or create passing evidence. | Test |

## Verification Plan

The existing TC-1963..1982 one-to-one AC mapping remains. Each listed partition
is a required separate assertion/control within its mapped test, not a choice
of one representative case. TC-1981 additionally verifies CON-4 determinism;
TC-1982 verifies CON-2 inertness; TC-1974 and TC-1975 verify CON-3 preservation.
CON-1 remains independently inspected against owner dependency use.

| Mapped criterion | Required independent partitions |
|------------------|---------------------------------|
| AC-5 / TC-1967 | Citation, suite declaration, unexecuted script, bare method name, merely validated Inspections table; each paired with the same target and absent qualified performed evidence |
| AC-7 / TC-1969 | `unevaluated`, `qualification-rejected`, `wrong-revision` and `selection-mismatch`, each alone and each beside a claim at the same target and locator; every non-waived cause beside a claim at another locator and at none |
| AC-8 / TC-1970 | Both waiver policies; an unbacked sibling row; a second cause on the waived target; a status lie on the waived row; a waiver naming no target and one from another selection; a waived criterion with an unwaived row tracing it; a waiver at the claim's locator and elsewhere |
| AC-9 / TC-1971 | Missing target, unknown ID, same display ID in another document/source, foreign selection, duplicate authored identity; lookup must expose the owner's distinct refusal |
| AC-15 / TC-1977 | AuthoredRow, RenderedRow and CombinatorialTable; unmapped criterion; changed captured selection; rendered-row renumbering never reuses an old binding by display ID alone |
| AC-19 / TC-1981 | Mismatched method, unknown method, empty method, criterion with no declared method, and the bridge's `unevaluated` and `qualification-rejected` results; separately assert CON-4 ordering/byte identity on reordered inputs |

Quire's criteria are assertions about reconciling the `BackingInput` the bridge
builds. The qualifier semantics behind each cause (authority, bounded reliance,
producer definition, tool and configuration, CI and manual association,
freshness) are Quoin's and are verified once, under Quoin FR-116: Quire cannot
depend on Quoin, and a second copy of those tests would need a second checker.

One obligation AC-4 no longer states is owed by an amendment to Quoin
FR-116-AC-5, which does not yet name it: for a declared `compile_fail` doctest
the expected compiler refusal is the passing verification act, and a wrong
compiler failure remains non-passing. The refusal is success only for the
declared `compile_fail` act.

Rendered identities SHALL be rebound through a newly issued owner selection
after row reordering/renumbering or captured selected-byte changes; neither an
unchanged rendered string nor the same ordinal alone permits reuse. A
CombinatorialTable identity names the owner's whole table, not an invented row.
TC-1977 SHALL preserve owner equality for unselected/excluded changes rather than
inventing a broader corpus digest. TC-1978 SHALL distinguish healthy empty
Complete inventory from empty selectors, malformed unknown-membership documents,
zero limits and exact-N limit stops. TC-1975 SHALL assert the new matrix status,
separate source/record binder lists and exact unbacked/no-symbol/status-lie delta;
TC-1974 SHALL assert legacy no-input byte identity independently of opted-in empty
input. No invented positive owner record is permitted to make these tests green.


TC-1963 through TC-1982 are reserved for AC-1 through AC-20 respectively. The
test matrix contains planned acceptance cases, not execution receipts. Before
implementation, bank each defect's real failure/control pair in the declarative
corpus with an attributed origin; assert both the intended finding and the
absence of spurious findings in its healthy control. A schema/setup failure is
not the intended behavioral RED. Quire's source-free cases SHALL use the public
`BackingInput` types, not a new fixture-only record format; they claim no
producer qualification.

The duplicate/conflict and latest-failure cases run both record orders. The source-preservation cases include existing source claims,
plain citations, and the declared no-symbol classification. Selection cases
include an unmapped criterion and a retained partial inventory. Documentation
examples are executed against the same supported public boundary as consumers.

## Dependencies

Quire's criteria need no unavailable owner runtime. Positive producer
qualification is not one of them: it is Quoin FR-116's, and no Quire test, a
`healthy` audit, a local configuration map or an inferred Test method
establishes it.

- [FR-050](./FR-050-declarative-coverage-computation.md), including the separate
  own-obligation-ID repair, owns row reconciliation. The bounded backing-input
  hook is an implementation integration point, not permission to weaken that
  repair or maintain another reconciliation algorithm.
- [FR-053](./FR-053-obligation-record.md) and PLAT-1165 own selected criterion
  identities and terminal completeness. Their reviewed contract precedes
  binding completeness; this feature does not replace `derive` or its census.
- [FR-077](./FR-077-trace-search-index.md) owns the source claims/citations
  distinction. Qualified claims add a separate origin, not fake symbols.
- [Quoin evidence store](ix://agent-ix/quoin/spec/functional/FR-030),
  [auditor](ix://agent-ix/quoin/spec/functional/FR-032), and
  [evidence-backed matrix](ix://agent-ix/quoin/spec/functional/FR-115) own the
  retained run/binding and actual-HEAD audit assembly. Inspection and Analysis
  use the owner's explicit method catalog and evidence kind. A missing kind or
  catalog is unanswerable, not proof of conformance.
- [Quoin FR-093 bounded producer reliance](ix://agent-ix/quoin/spec/functional/FR-093)
  owns the bounded-reliance decision, its permitted downstream uses, accepted
  limitations and invalidation. The bridge passes that original decision and its
  current observation to the FR-116 qualifier; an accepted FR-093 assessment
  alone does not qualify an act.
- [Quoin FR-116](ix://agent-ix/quoin/FR-116) owns the positive qualification
  premises, the typed qualification input and the result categories this
  feature maps. The read-only audited-input handoff is the input table and
  bridge invocation specified above. A healthy audit alone does not establish a
  compatible method kind or the required provenance/configuration
  qualification; only the FR-116 decision does.
- The existing Quoin run outcome is Pass/Fail/Skip/Error. Skip shall not be
  locally relabeled as a waiver, and no replacement store/schema is authorized.
  A waiver is its own signed record, which the Quoin owner defines and admits;
  producer trust decisions and unknown-field preservation do not supply one.
- IR-1006 owns the IR/RT method-consumer acceptance fixtures and remeasurement
  against this single channel. IR-499, IR-1003, and the broader architecture
  gate remain separate consumer acceptance scopes.

- The `spec-artifacts-process` module owns the `Inspections` declaration/schema
  and obligation-reference validation. It supplies the performed-Inspection
  producing artifact and its mapping to the shared Quoin run/binding with actor,
  source and retained locator; Quire consumes that owner-produced evidence.
  Merely validating the declaration supplies neither performance nor a passing
  outcome. This producer handoff is coordinated with that owner; it is not a
  new Quire Inspections parser or evidence store.

## Change record

PLAT-1160 / PR #550 review repair explicitly extends FR-050-AC-16 and AC-47..49
for opt-in retained backing, adds the conditional strict inventory premise,
names the Rust input/audit path, and lists blocked owner acceptance. It leaves
legacy source-only behavior and #515's own-obligation-ID repair intact. Planned
tests remain unexecuted; no coverage count, banking grade or owner qualification
is claimed by these normative changes.

PLAT-2006 (supersedes the "planned tests" and "blocked" statements above):
AC-1..4, AC-7, AC-11 and AC-19 are restated as reconciliation assertions over
`BackingInput`, leaving qualifier semantics to Quoin FR-116; AC-8 records the
waiver ruling (`waived` cause, `WaiverPolicy`); AC-17 names its executable
example; a verified execution attestation and a signed-commit manual record are
admission mechanisms.
