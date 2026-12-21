---
id: FR-103
title: "Versioned path queries over a resolved corpus"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-027"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-085"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-096"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-099"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-100"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-012"
    type: "traces_to"
---

# FR-103: Versioned path queries over a resolved corpus

## Description

When a caller submits a versioned path query, quire-rs SHALL return bounded,
ordered path witnesses over an immutable resolved corpus and a named traversal
policy. Each witness SHALL preserve the declaration that justifies each hop.
Consumers can then reproduce a structural answer and link independent
authority and use evidence to the same path.

### Relationship to existing queries

[FR-027](./FR-027-whole-spec-query-api.md) continues to define direct lookups.
This requirement adds a typed library operation over the same loaded structure.
[FR-085](./FR-085-cross-repository-edge-resolution.md) supplies edge resolution,
including its rule for a missing member with a colliding id. Traversal reuses
the existing resolver and extraction provenance. An edge occurrence retains
its own declaration location even where the FR-026 adjacency view deduplicates
several declarations into one logical edge.

[FR-096](./FR-096-flow-rules.md) may reuse the navigation primitive over the
same corpus. Its two-step limit, inverse handling, field comparison, endpoint
set semantics and findings remain defined there. The path query reports
witnesses even where several lead to the same endpoint.
[FR-099](./FR-099-diff-impact-analysis.md) still owns source-diff selection,
nearest-linked callers, symbol deduplication and existing reason chains. Any
future FR-099 adoption of the traversal primitive must reproduce those
semantics.

### Comparison with AGE-1602

[AGE-1602](https://linear.app/agent-ix/issue/age-1602) concerns impact propagation
over a code graph. Both contracts separate policy version, graph/source
revision and result shape, use an explicit direction and eligibility decision
per edge family, expose caps and graph health, and stop propagation on an
unknown or ambiguous relation. This requirement applies those principles to
resolved corpus paths. AGE-1602 owns its code-graph families and confidence
rules. A code-graph producer can supply a versioned reference through the
evidence join below, with its own coverage and outcome intact.

## Inputs

The library accepts a loaded resolved corpus, its loaded modules, and a typed
request with the following JSON representation. Objects are closed. Listed
keys are required unless marked optional. Invalid types, unknown keys,
duplicate JSON keys, unsupported schema versions and malformed values return
`invalid_request`. Strings used as identifiers are nonempty and compare
exactly unless a normalization rule is stated. Integers are JSON integers.

| Request key | Value |
|---|---|
| `schema` | `quire.path-query/v1` |
| `policy` | `{id, version}`, the exact policy pair |
| `members` | Nonempty array of `{repo, revision, coverage}` with one entry per member in scope. `repo` is an FR-085 member identity, `revision` identifies an immutable producer snapshot, and `coverage` is `complete`, `partial`, `stale` or `unavailable`. |
| `scope` | A case-sensitive, caller-defined scope identifier used in evidence binding, such as a deployment or tenant. Graph membership is controlled by `members`. |
| `as_of` | UTC time in the format `YYYY-MM-DDTHH:MM:SSZ`, with calendar validation and seconds 00–59. No wall-clock default. |
| `seeds` | Nonempty array of FR-100 addresses in the canonical wire encoding below. Duplicate normalized addresses collapse to one seed. |
| `steps` | Ordered array of up to 64 named steps, possibly empty. |
| `limits` | `{max_depth, max_paths, max_work}`, in the inclusive ranges 0–64, 1–10,000 and 1–100,000 respectively. |
| `evidence` (optional) | `{required_kinds, records}` for the local evidence join below. Omission means two empty arrays. |

A step is `{name, family, direction, from_types, to_types, repeat, where}`.
`name` is unique in the request. `direction` is `forward` or `reverse`.
`from_types` and `to_types` are nonempty sets of module-declared type names
for the current and reached nodes in the requested direction. A node's type
is its FR-100 `object` or its `type` when it has no `object`.
`repeat` is `{min, max}` with `0 <= min <= max <= 64`.
`where` is an AND-list of `{on, field, op, value?}` filters. `on` is
`edge` or `target`, where `target` is the reached node in the requested
direction. Field names are module-declared top-level scalar keys for the
selected family or reached type. `op` is `eq`, `present` or `absent`.
`eq` requires a string, boolean or integer `value` of the declared type;
the other operators omit `value`. Comparisons use exact type and value.
Null and absent values both count as absent on a readable record. Unknown or
unreadable fields emit `missing_field` and block the hop, including for
`absent`. An empty list places no field constraint.

Wire addresses use `ix://<org>/<repo>/<id>`. The authority is lowercase ASCII
for comparison and output per FR-085. Percent-encode every UTF-8 byte of the
local id outside the URI unreserved set (`A-Z a-z 0-9 - . _ ~`), with
uppercase hex digits. The decoded id is the verbatim FR-100 local id.
Percent-encoded slashes stay inside the id component. An unqualified CLI or
library seed returns `ambiguous_seed` with its sorted candidate addresses if
two or more scoped members hold that local id. Other bare or noncanonical
forms return `invalid_seed`. This wire rule leaves FR-100 document reference
spelling and resolution intact. A qualified member/id absent from the
requested input is a gap, never resolved by bare id. A seed whose repo is
outside `members` returns `invalid_seed`.

### Traversal policy and source state

A loaded module declares `traceability.path_policies` as a list of
`{id, version, families}`. Each exposed family is keyed by
`<module package>:<family>` and resolves to the module's declared relation
verb and allowed endpoint types. `traceability.path_families` maps that key to
`{verb, from_types, to_types, edge_fields}`: the endpoint sets are in authored
direction and `edge_fields` maps key to `string`, `boolean` or `integer`.
Target fields use the reached type's loaded schema. These declarations
can add traversal metadata to an existing relation; they do not introduce
a new edge resolver. A type filter must be a subset of the family endpoints
in the requested direction. `families` in a policy maps each exposed family to
`{directions, minimum_confidence}`. The directions are a set of
`forward` and `reverse`; the empty set explicitly excludes the family.
`minimum_confidence` is `declared` or `verified`. These grades say how the
producer classifies the occurrence. A valid authored occurrence has
`declared` confidence. A producer can supply a `verified` grade only with
an attached, version-bound producer reference. `unknown` is below
`declared` and is never eligible. Confidence here describes the evidence for
the edge, with authority and use represented separately.

The loaded policy set SHALL assign one disposition to every family exposed to
the query by its loaded modules. Duplicate policy ids and versions, duplicate
family declarations at the same qualified name, or omitted dispositions in
the selected policy return `invalid_policy`. An unavailable id/version
returns `unknown_policy`. A step naming an unrecognized family returns
`invalid_step`. A step naming a policy-excluded direction returns
`policy_refusal`. Policy versions are immutable. A disposition, confidence
rule or meaning change requires a new policy version, independent of the
graph schema and source revisions. Quire SHALL use authored orientation and
explicit direction. A module-declared inverse can appear as a distinct family
only with its own policy disposition and a trace to the authored occurrence.

Duplicate normalized member identities return `invalid_request` for
`members`. The loader supplies the actual snapshot identity and any coverage degradation
for each member. A revision mismatch is fatal (`revision_mismatch`). If a
named snapshot is unavailable, the engine emits `missing_member`. Partial or
stale snapshots emit `partial_source` or `stale_source`. A loader-detected
loss of coverage takes precedence over a claim of completeness. Known paths
from such snapshots remain visible, with the corresponding gaps. A completely
unavailable input returns an empty partial report for valid request and
policy. Declared validity uses half-open intervals `[from, until)`; either
endpoint can be absent, which means unbounded on that side. Missing interval
metadata on an otherwise readable declared edge means a timeless declaration.
An unreadable or invalid interval produces `invalid_validity`. Query time
selects edge validity within the pinned snapshots and does not select or fetch
source revisions.

## Behavior

The engine SHALL enumerate all matching witnesses up to the declared limits.

1. Order normalized seeds lexically by UTF-8 bytes. For each seed, start
   step zero with its repetition count zero. An empty step list yields a
   zero-hop witness rooted at the seed. For an active step, take the zero-hop
   transition to the next step first whenever the minimum count has been met.
   Take one-hop transitions for the current step in occurrence order only
   while its count is below `max`. Start each new step with its count zero.
2. An occurrence is identified by `{repo, revision, path, span, family}`.
   `repo` and `revision` are those of the authoring source. `path` is its
   repository-relative slash-separated file path. `span` is `[start, end]`,
   a nonempty half-open interval of UTF-8 byte offsets from the start of that
   file. Every occurrence has one source, authored target and family. Two
   copies of the same key with different content yield an `ambiguous_edge`
   gap. Exact duplicate observations of the same occurrence collapse.
3. A forward candidate is an occurrence at the current node as authored
   source. A reverse candidate is an occurrence whose resolved authored
   target is the current node. An unresolved reverse declaration cannot be
   attributed to any node. Record a gap for an unresolved occurrence of a
   queried reverse family in the scoped inventories once, conservatively, if
   its authored target cannot rule out the scoped members. Resolved edges
   crossing out of the declared scope are excluded in either direction.
   A dangling target whose authored address names a member outside
   `members` is excluded by scope. Within scope, an occurrence with an invalid
   validity interval emits a gap.
   Skip an occurrence outside its known validity window or outside a known
   step type or field predicate. A family endpoint mismatch emits
   `type_mismatch`; apply that check before narrower step type filtering.
   Resolve eligibility in this order: scope, validity, family types and
   narrower known step types, occurrence identity and target resolution,
   confidence, then field predicates and provenance. At the first failed
   check emit its gap, if any, and stop considering that occurrence.
4. Sort each candidate list by reached address (the unresolved target uses
   its authored spelling), then by the occurrence tuple in the field order
   above. Compare addresses, strings and paths by UTF-8 bytes and offsets
   numerically. Within one repetition of a named step, seed the visited set
   with its starting node and skip any hop back to a node already on that
   branch for that step. Each sibling branch gets its own visited set.
   Entering the next named step resets that set at the current node.
5. Traverse in depth-first order using the transition order above. One
   consumed edge is one unit of depth. Bounds on repetitions and cycle
   pruning are part of the query. Crossing `max_depth` with an otherwise
   eligible transition records `max_depth` truncation and prunes that
   transition. Emit the first `max_paths` distinct completed paths. On
   discovering the first additional complete path, record `max_paths`
   truncation and stop. Deduplicate by seed and ordered
   `(step, direction, occurrence, reached address)` sequence. Count one
   unit of work per seed lookup, per visited search state (including an
   accepting state), and per occurrence considered in a forward, reverse or
   reverse-gap scan. An occurrence appearing again in another state costs
   another unit. Scan reverse gaps first, by family and occurrence tuple,
   then visit seeds. A further work unit beyond `max_work` records
   `max_work` truncation and stops. Merely attaining a bound without
   suppressed work is exhaustive.
6. A witness SHALL include each hop's named step, requested direction,
   reached address, and source occurrence. Thus two independent declarations
   or diamond branches yield distinct witnesses; the same endpoint can appear
   in several paths. A source span that is unavailable emits `missing_span`
   and does not extend the path.

### Evidence binding

Each completed path reports structural reachability in the corpus. Evidence
joins carry independent, producer-supplied statements. The engine SHALL
attach an authority verdict only from a supplied authority record and a use
outcome only from a supplied observation. It SHALL preserve the native
producer's distinction between an authorized action, a denied attempt and
execution. A reachable path alone carries no authority or use outcome.

A join key is the full tuple `{root, hops, scope, as_of, members, policy}`.
`root` and `hops` are the exact canonical witness, with declared occurrence
locations. `members` is the sorted array of `{repo, revision}` pairs for the
entire query. Consumers store the key as these fields, not as a local
identifier, title, URI alone or fuzzy match. The query owner supplies
normalized local records, each
`{kind, binding, producer, record_id, record_revision, outcome}`. For a
given producer, the pair `(record_id, record_revision)` identifies one
immutable native artifact. The engine pins it without interpreting its native
format. The `binding` is the full join key. Producer role and kind mappings
are:

| Producer token | Native identity retained in `record_id` | Accepted `kind` |
|---|---|---|
| `quire` | Canonical FR-100 address or producer export id | `declaration` |
| `quoin` | Audit/verdict or observation record id, with the accepted export and policy premises represented by the binding | `authority`, `observation`, `assessment` |
| `filament` | Producer-qualified proof, result or observation id from the supplying adapter | `authority`, `observation`, `assessment` |
| `dossier` | Package-qualified manifest item or finding id | `package` |

`outcome` is `allow`, `deny` or `unknown` for `authority`, and
`executed`, `denied_attempt`, `not_observed` or `unknown` for
`observation`. For other kinds it is a nonempty opaque producer value.
Producer records are inputs from caller-selected adapters. The engine SHALL
validate their binding and preserve their outcome. Producer authenticity,
policy evaluation, event correlation, profile applicability and package
verification remain with their producers. In particular, `not_observed`
represents the supplied record's conclusion within its pinned scope.

Match only exact binding tuples, with canonical addresses and member ordering.
Same-key duplicated native records with identical content collapse. Different
content at the same `(producer, record_id, record_revision)` emits
`ambiguous_evidence` and neither version joins. For each kind named in
`required_kinds` without an unambiguous exact match, emit
`missing_evidence` on the path and leave that kind empty. Evidence for another
time, snapshot, scope, policy or route cannot clear this gap. Several distinct
matching records, including differing outcomes, remain separately visible;
the engine derives no aggregate verdict. Every attached record retains
`kind`, `producer`, `record_id`, `record_revision` and `outcome`.

## Outputs

A report is the closed object below. Object order follows field order shown
here and in the definitions. UTF-8 lexical order applies to sorted strings.
Arrays are present even when empty.

| Key | Value |
|---|---|
| `schema` | `quire.path-report/v1` |
| `policy`, `scope`, `as_of` | The exact request premises in this order. |
| `members` | The scoped member list, with effective coverage, ordered by normalized repo. Entries use `{repo, revision, coverage}`. |
| `limits` | The request limits in the input field order. |
| `paths` | The ordered distinct witness objects `{root, hops, evidence}`. A hop is `{step, direction, occurrence, reached}`. Evidence is an array of joined records in the returned field order above, sorted by `(kind, producer, record_id, record_revision)`. |
| `gaps` | Distinct `{code, repo, step, occurrence, reference, path}` entries. Absent context uses null. Member gaps name their member in `repo`. Occurrence gaps name the author's repo and source occurrence when known. `reference` is the authored target for a dangling edge or type mismatch, canonical address for a missing seed, field for a missing field, kind for missing evidence, or native record id for ambiguous evidence. `path` is `{root, hops}` for missing evidence and null otherwise. |
| `truncation` | Array of distinct applicable tokens `max_depth`, `max_paths`, `max_work` in that order. |
| `status` | `complete` if both gaps and truncation are empty, otherwise `partial`. |

The gap codes are `missing_member`, `partial_source`, `stale_source`,
`missing_seed`, `dangling_target`, `ambiguous_edge`, `type_mismatch`,
`insufficient_confidence`, `missing_field`, `invalid_validity`,
`missing_span`, `missing_evidence` and `ambiguous_evidence`.
Sort by `(code, repo, step, occurrence, reference, path)`, with nulls first.
Compare a path by its root and then its hop tuples in order.
A producer declaration outside a family-invalid endpoint type contributes
`type_mismatch`; a valid family endpoint outside a step's selected subtype
simply does not match.

A fatal error is `{code, subject, candidates}`. `subject` is the offending
query field, seed, policy id and version (`<id>@<version>`), step name or
member identity. `candidates` is the
sorted array of possible canonical seed addresses for `ambiguous_seed`,
and empty otherwise. Validation order is request shape and values, policy
and steps, source revision checks, then seeds, using request order within
each phase except member revision checks in canonical repo order. Request
shape errors use the first invalid field in schema field order, with unknown
keys sorted last. Fatal errors yield no report.

A complete report with no paths establishes zero matches only for its pinned
scope and policy. A partial report cannot establish absence. Packagers
preserve the report's status and original join keys when redacting material.
Two runs with the same effective inputs SHALL yield identical outputs under
input member, declaration and seed reorder. The library uses indexes and
source facts from the already-loaded corpus and modules. Evaluation requires
no reparsing, network, repository writes or new source reads.

### Conformance vector format

The [vector file](../assets/path-query-v1-vectors.json) uses dictionary labels
to keep the corpus, requests and expected results together. A consumer
constructs the normalized engine inputs and comparisons as follows.

- Read `families` and `policy` as module declarations and `types` as
  module object types with no scalar target fields. A node tuple is
  `[repo, local_id, type]`. Its canonical address follows the request
  encoding. An edge tuple is `[source_node, target_node_or_address, family,
  path, span, fields, interval?]`; the source node's member supplies repo and
  revision. The fixture edges have declared confidence. An absolute target
  address absent from `nodes` is dangling. The fixture supplies spans directly
  as extraction data. The synthetic revision ids are opaque engine snapshot
  pins.
- Start each request from `query`. Replace its top-level fields with
  `override` and append `add_members`, if present. Expand `seeds` from node
  labels, leaving literal inputs verbatim. Expand `steps` by dictionary
  lookup. With `reverse_input`, also run a second time with the seed,
  member, module-family and edge input orders reversed and compare bytes.
- A path dictionary entry is `[root_node, [[step_label, edge_label], ...]]`.
  Expand each hop to its step name and direction, occurrence, and reached
  address according to direction. A record tuple is
  `[kind, path_label, producer, record_id, record_revision, outcome,
  binding_overrides?]`. Build its binding from the expanded witness and the
  current request premises, then replace any listed binding fields. Supply
  only the records listed in a case's `evidence.records`.
- For `expect`, compare the status, expanded ordered paths, and ordered
  joined records for each path. Paths omitted from `joins` have an empty
  evidence array. Each gap tuple is
  `[code, repo, step_name, edge_label, reference, path_label]`. Expand
  occurrence and path labels when present. Omitted `gaps` and `truncation`
  mean empty arrays. Compare the report's other fields to the effective
  request premises and report schema. For `expect_error`, compare the full
  typed error object and require the absence of a report.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-103-AC-1 | Qualified forward and reverse queries preserve exact occurrence witnesses, including both diamond branches, independent parallel edges, ordered named steps and seed-only results. Reordering seeds, members and edges preserves the report bytes; the query never reparses a source. | Test |
| FR-103-AC-2 | T7 diagnostic paths carry vibration to the historian and supplier, excluding commands. The bound vendor decision applies from 09:00 inclusive to 11:00 exclusive UTC. The read path can carry a decision and an independent use outcome, with neither derived from reachability. | Test |
| FR-103-AC-3 | Clinician and support cases return their separate decision witnesses; the supplied denied support attempt remains distinct from an executed clinician read. A stale, unavailable or differently bound producer record cannot satisfy a required evidence kind. | Test |
| FR-103-AC-4 | Bare colliding seeds return sorted qualified candidates. A scoped missing member or dangling edge yields a named gap with no traversal across that reference, even when another member holds the same local id. | Test |
| FR-103-AC-5 | A cycle is pruned per branch and step while alternative witnesses survive. Each reached cap emits its own truncation token only if it suppresses work or a result. Definitively empty and incomplete empty reports have different status. | Test |
| FR-103-AC-6 | An unknown policy version, undeclared family, or forbidden direction yields the specified typed error. An ambiguous relation and an edge below the policy confidence floor yield gaps and cannot propagate. Partial and stale sources remain explicit in output. | Test |
| FR-103-AC-7 | Exact joins retain source and native record versions across Quire, Quoin, Filament and Dossier. A mismatched scope, source revision, as-of time, policy or path leaves a gap. Conflicting copies of a native record cannot join. | Test |
| FR-103-AC-8 | The machine-readable [conformance vectors](../assets/path-query-v1-vectors.json) can be consumed as test data without any domain-specific behavior in the traversal engine. | Test |

## Dependencies

- [FR-027](./FR-027-whole-spec-query-api.md), [FR-085](./FR-085-cross-repository-edge-resolution.md),
  [FR-096](./FR-096-flow-rules.md) and [FR-100](./FR-100-record-identity.md).
- Quoin's [read-only evidence graph analysis](ix://agent-ix/quoin/spec/functional/FR-062)
  preserves exact accepted source and module premises when joining audit evidence.
- [quire-cli FR-050](ix://agent-ix/quire-cli/spec/functional/FR-050) owns
  the caller-facing invocation, rendering and exit codes.
