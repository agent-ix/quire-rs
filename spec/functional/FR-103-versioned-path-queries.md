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
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-067"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-076"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-012"
    type: "traces_to"
---

# FR-103: Versioned path queries over a resolved corpus

## Description

When a caller submits a valid versioned path query against a resolved policy,
quire-rs SHALL return bounded, ordered path witnesses over the available
immutable corpus. If request or policy validation fails, then quire-rs SHALL
return a typed error without a report. Each witness SHALL preserve the
declaration that justifies each hop.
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
same corpus. Its three-step limit, inverse handling, field comparison, endpoint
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

The library accepts either a loaded resolved corpus or an explicit absent
corpus when no scoped snapshot can be loaded. Both forms take the loaded
modules and a typed request with the following JSON representation. Objects
are closed. Listed keys are required unless marked optional. Invalid types,
unknown keys,
duplicate JSON keys, unsupported schema versions and malformed values return
`invalid_request`. Strings used as identifiers are nonempty and compare
exactly unless a normalization rule is stated. Integer field values and
`eq` operands range from −9,223,372,036,854,775,808 through
9,223,372,036,854,775,807 inclusive. The JSON number must use integer syntax,
with no fraction or exponent. An operand outside that range is invalid.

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
Null and absent values both count as absent on a readable record. An existing
value of the wrong type or outside its allowed range is unreadable. Unknown or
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
`{verb, from_types, to_types, declarations, edge_fields, metadata_field?}`.
The endpoint sets are in authored direction. `declarations` is a nonempty
set drawn from `frontmatter` and `relationship_row`. `edge_fields` maps
field names to `string`, `boolean` or `integer`. `metadata_field` names an
optional top-level property in the source types' schema.
Target fields use the reached type's loaded schema. These declarations
can add traversal metadata to an existing relation; they do not introduce
a new edge resolver. A type filter must be a subset of the family endpoints
in the requested direction. `families` in a policy maps each exposed family to
`{directions, minimum_confidence}`. The directions are a set of
`forward` and `reverse`; the empty set explicitly excludes the family.
`minimum_confidence` is `declared` or `verified`. These grades say how the
producer classifies the occurrence. A valid authored occurrence has
`declared` confidence. Verified confidence requires a producer reference
attached to the exact occurrence under the load-time rules below. `unknown` is below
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
`/members`. The loader supplies the actual snapshot identity and any coverage degradation
for each member. A revision mismatch is fatal (`revision_mismatch`). If a
named snapshot is unavailable, the engine emits `missing_member`. Partial or
stale snapshots emit `partial_source` or `stale_source`. A loader-detected
loss of coverage takes precedence over a claim of completeness. A file or
directory that the load of a member could not read
([FR-024](./FR-024-parallel-repo-walk.md), AC-13 to AC-15) is such a loss, and
so is a loaded document with a relationship that gives no occurrence because its
entry, its row or the document's own id cannot be read. A record that lost
its whole content or its frontmatter block is such a loss too, although it states
no id: a document file that is empty or holds only white space, and a file
without a frontmatter block that stands in a record folder. A record folder is
the directory `spec` of the member, everything below it included, and every
directory that holds a loaded document whose `object` or `type` names a loaded
archetype, with the directories below it; the member root counts only for the
files that stand in it. The member is what stands at or below the walk root, so
these directories are read from there, whatever stands above it; a walk root
called `spec` is itself the directory `spec`, as is one that the path from the
repository root places below `spec`. When no document of the member was loaded,
any directory called `spec` in the path counts. A file named `README.md` that has text is not a record.
Prose elsewhere stays outside the corpus. Each
emits one `partial_source` with the path in `reference`, in place of the one
without a `reference`. The path of an unread input is relative to the member's
repository root, the nearest directory at or above the walk root (at or above
the unread entry when no document was loaded and the entry is absolute) that
holds `.git`, so the model's `exclude` globs, which are written from that root,
apply to it. Where no `.git` is found, the path is relative to the walk root,
and when no document was loaded it is the path as the load gave it, as it also
is for every relative entry of a member without a walked document. The caller of `load_documents` SHALL add a diagnostic for
every document of the snapshot that it does not hand over. Known paths
from such snapshots remain visible, with the corresponding gaps. With an
absent corpus, the engine validates request shape, policy, steps and seed
syntax and scope. It reports one `missing_member` per scoped member, with
empty paths and truncation. A seed in an unavailable member adds no
`missing_seed` gap. Only a lookup in an available member can emit that gap.
The absent-corpus form uses no empty `Spec` and performs no search work.
Declared validity uses half-open intervals `[from, until)`; either
endpoint can be absent, which means unbounded on that side. Missing interval
metadata on an otherwise readable declared edge means a timeless declaration.
An unreadable or invalid interval produces `invalid_validity`. Query time
selects edge validity within the pinned snapshots and does not select or fetch
source revisions.

### Loaded occurrences

The corpus loader SHALL retain located declarations before collapsing logical
edges. For a family enabling `frontmatter`, it retains each matching
FR-026 `relationships` entry with the byte span of that YAML entry. The
span starts at its sequence marker and ends after its last value, exclusive
of the following line terminator. For `relationship_row`, source types
must opt in to [FR-076](./FR-076-relationships-extraction.md)-AC-25. The
loader retains each matching row with its full `sourceSpan` and any readable
authored target, including a rejected row with an identifiable verb. A
frontmatter entry and a row with different spans remain distinct. Prose
links continue to feed FR-026's ordinary adjacency.

The loader resolves each retained target through FR-026 and FR-085 using
the appropriate frontmatter or FR-076 id-only grammar. It retains a typed
disposition beside the raw occurrence. Missing targets become
`dangling_target`; kind mismatches become `type_mismatch`; other rejected
rows whose verb can be assigned to a family become `invalid_declaration`.
An unreadable declaration whose family cannot be identified degrades its
member's coverage. None of these dispositions yields a traversable edge.
The loader retains the full ambiguity inventory from
[FR-025](./FR-025-spec-corpus-model.md) before the first-wins lookup. An
address with multiple declarations within a member produces one
`ambiguous_node` gap for the scoped member. The engine SHALL block every
seed and occurrence incident to that address. Legacy FR-025 lookups keep
their first-wins behavior.

Where a family declares `metadata_field`, the loader reads that property
as an occurrence-keyed map on the source declaration. Keys are
`frontmatter:<zero-based relationships ordinal>` or `row:<Name>`.
Each value is `{fields?, valid_from?, valid_until?, verification?}`.
The `fields` object uses the family field declarations. The validity
bounds use the request time format; two bounds require `valid_from`
strictly before `valid_until`. `verification` is a native producer key
`{producer, record_id, record_revision}` supplied by the source adapter
after it qualifies the exact occurrence and snapshot under the producer's
contract. It gives the occurrence verified confidence. An admitted,
readable occurrence with no verification has declared confidence. A
malformed verification has unknown confidence. An absent metadata entry
means empty fields and unbounded validity. An unreadable metadata entry
does not establish field absence or valid time.

The loader SHALL build the occurrence indexes from the parsed source and
the supplied modules before path queries execute. Query execution consumes
the indexes, recorded dispositions and provenance without parsing text.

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
   file. Every occurrence has one source, authored target and family. At
   index construction, compare the full normalized contents of all copies
   of each key, including endpoints, disposition, validity, field values,
   and verification. Collapse exact copies. Mark conflicting keys ambiguous
   before any scope, time, type or field predicates are applied. Index each
   ambiguous key at every possible endpoint. At any candidate evaluation it
   emits `ambiguous_edge` and none of its copies can extend a path. Within
   a single candidate list, the key appears once, ordered using its smallest
   candidate reached address.
3. A forward candidate is an occurrence at the current node as authored
   source. A reverse candidate is an occurrence whose resolved authored
   target is the current node. Candidate lists use scoped current nodes.
   Evaluate occurrence identity first. Skip resolved endpoints outside
   `members` and dangling targets that explicitly name an out-of-scope
   member. Block duplicate node addresses as stated above. Next check
   validity, then known family and step endpoint types, other known
   declaration rejections, confidence, field predicates and provenance.
   A valid interval outside the query time or a known step predicate
   mismatch excludes the candidate. An invalid interval, family type
   mismatch, other rejected declaration, insufficient confidence, unreadable
   field or missing span emits its gap. A known target or source type
   mismatch at the family level takes precedence over a narrower step type
   mismatch. An otherwise eligible candidate with a missing target emits
   `dangling_target`. The first failed check ends consideration.
4. Before seed search, scan rejected or unresolved authored targets unable
   to appear in a reverse adjacency. Do this once per reverse step with
   `repeat.max > 0`, in request order, by occurrence tuple within a step.
   Scan only its family and scoped authored sources. Charge each candidate
   even if an eligibility check excludes it. Apply the same checks in the
   same order using known sides only. The authored source is the reverse
   reached node for `to_types` and `target` predicates. An unknown current
   node type never excludes the candidate. A surviving unresolved candidate
   emits `dangling_target` attributed to that step name. A candidate can
   therefore yield a gap for two different step names. The scan reports
   gaps without generating reverse hops.
5. Sort each candidate list by reached address (use an unresolved target's
   authored spelling, or the empty string if missing), then by the
   occurrence tuple in the field order above. Compare addresses, strings and paths by UTF-8 bytes and offsets
   numerically. At entry to a named step, seed the visited set
   with its starting node and skip any hop back to a node already on that
   branch for that step. Each sibling branch gets its own visited set.
   Entering the next named step resets that set at the current node.
6. Traverse in depth-first order using the transition order above. One
   consumed edge is one unit of depth. Bounds on repetitions and cycle
   pruning are part of the query. Crossing `max_depth` with an otherwise
   eligible transition records `max_depth` truncation and prunes that
   transition. Emit the first `max_paths` distinct completed paths. On
   discovering the first additional complete path, record `max_paths`
   truncation and stop. Deduplicate by seed and ordered
   `(step, direction, occurrence, reached address)` sequence. Count one
   unit of work per seed lookup, per visited search state (including an
   accepting state), and per occurrence considered in a forward, reverse or
   reverse-gap scan. Charge an occurrence immediately before checking its
   eligibility, then traverse its eligible branch to completion before
   charging the next sibling. Reading the next ordered key from an index
   does not charge for the remaining siblings. An occurrence appearing
   again in another state or reverse step costs another unit. Charge a seed
   immediately before lookup and a state on entry before either advancing
   steps or visiting edges. A seed in an unavailable scoped member is
   skipped without a lookup. A further work unit beyond `max_work` records
   `max_work` truncation and stops. Merely attaining a bound without
   suppressed work is exhaustive.
7. A witness SHALL include each hop's named step, requested direction,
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
entire query. Bindings use the same scope, time, policy and canonical address
types as a query. An occurrence span uses unsigned 64-bit offsets with
`start < end`. A binding accepts up to 64 hop objects in witness order.
Its member array is nonempty, sorted by normalized repo and unique by repo.
The spelling and shape of a binding are validated without comparing it to the
current request. A well-formed binding for another witness or snapshot is a
nonmatch.

`required_kinds` is a duplicate-free array drawn from `declaration`,
`authority`, `observation`, `assessment`, and `package`.
`records` is an array of normalized local records, each
`{kind, binding, producer, record_id, record_revision, state, outcome, premises}`. For a
given producer, the pair `(record_id, record_revision)` identifies one
immutable native artifact. The engine pins it without interpreting its native
format. Producer role and kind mappings
are:

| Producer token | Native identity retained in `record_id` | Accepted `kind` |
|---|---|---|
| `quire` | Canonical FR-100 address or producer export id | `declaration` |
| `quoin` | Audit/verdict or observation record id, with its accepted export premises | `authority`, `observation`, `assessment` |
| `filament` | Producer-qualified proof, result or observation id from the supplying adapter | `authority`, `observation`, `assessment` |
| `dossier` | Package-qualified manifest item or finding id | `package` |

`state` is `current`, `stale` or `unavailable`. The adapter SHALL determine
that state for the record's binding and producer premises under the producer's
contract, including validity at the bound as-of time. The engine joins only
`current` records. For an otherwise matching record marked `stale` or
`unavailable`, the engine reports `stale_evidence` or `unavailable_evidence`
against the affected path and producer key.

`outcome` is `allow`, `deny` or `unknown` for `authority`, and
`executed`, `denied_attempt`, `not_observed` or `unknown` for
`observation`. For other kinds it is a nonempty opaque producer value.
It is null for `unavailable`, and can be null or a valid value for `stale`.
Producer records are inputs from caller-selected adapters. The engine SHALL
validate their binding and preserve their outcome. Producer authenticity,
policy evaluation, event correlation, profile applicability and package
verification remain with their producers. In particular, `not_observed`
represents the supplied record's conclusion within its pinned scope.

For Quoin, `premises` carries the producer-accepted
`{format, format_version, modules}` from
[FR-067](./FR-067-versioned-assurance-export.md). `format` is a nonempty
string and `format_version` a positive unsigned 32-bit integer. `modules`
uses the FR-067 `[{name, version, schemas: [{archetype}]}]` shape with its
canonical module and schema order and unique names. For `unavailable` it can
be null. Every other producer uses null. The Quoin adapter SHALL copy the
accepted producer premises, including the accepted export contract for a
Quoin FR-062 verdict. For an otherwise matching current Quoin record, the
engine SHALL compare the entire tuple with `quire-assurance`, version 1
and the exact FR-067 module premises of the query's loaded registry. Missing,
unavailable or different registry premises give
`evidence_premise_mismatch` and the record cannot join.

Match only exact binding tuples, with canonical addresses and member ordering.
Same-key duplicated native records with identical content collapse. Different
content at the same `(producer, record_id, record_revision)` emits
`ambiguous_evidence` with that full key and neither version joins. Detect
these conflicts before testing a record's binding, state or assurance
premises. For each kind named in
`required_kinds` without an unambiguous exact match, emit
`missing_evidence` on the path and leave that kind empty. Evidence for another
time, snapshot, scope, policy or route cannot clear this gap. Several distinct
matching records, including differing outcomes, remain separately visible;
the engine derives no aggregate verdict. Every attached record retains
`kind`, `producer`, `record_id`, `record_revision`, `outcome` and `premises`.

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
| `gaps` | Distinct `{code, repo, step, occurrence, reference, path, evidence_ref}` entries. Absent context uses null. Member gaps name their member in `repo`. Occurrence gaps name the author's repo and source occurrence when known. `reference` is the authored target for a dangling edge or type mismatch, canonical address for a missing seed or ambiguous node, field for a missing field, or kind for missing evidence, or the path of a document that was not read for a partial source. `path` is `{root, hops}` for missing, stale, unavailable or premise-mismatched evidence. `evidence_ref` is `{producer, record_id, record_revision}` for stale, unavailable, premise-mismatched or ambiguous evidence. |
| `truncation` | Array of distinct applicable tokens `max_depth`, `max_paths`, `max_work` in that order. |
| `status` | `complete` if both gaps and truncation are empty, otherwise `partial`. |

The gap codes are `missing_member`, `partial_source`, `stale_source`,
`missing_seed`, `ambiguous_node`, `dangling_target`, `ambiguous_edge`,
`type_mismatch`, `invalid_declaration`, `insufficient_confidence`,
`missing_field`, `invalid_validity`, `missing_span`, `missing_evidence`,
`stale_evidence`, `unavailable_evidence`, `evidence_premise_mismatch`
and `ambiguous_evidence`.
Sort by `(code, repo, step, occurrence, reference, path, evidence_ref)`, with nulls first.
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
each phase except member revision checks in canonical repo order. A malformed
nested field, including a bound occurrence, evidence kind or out-of-range
operand, returns `invalid_request` with the first invalid field as an
RFC 6901 JSON Pointer. Use schema field order, array index order and unknown
keys last in lexical order. Point to the containing object when the error
prevents selection of a field, and use the empty pointer when the JSON
document cannot be read. Fatal errors yield no report. The
`quire-rs::Diagnostic::PathQueryError` variant exposes the same fields and
identifies itself in JSON as `kind: "PathQueryError"`.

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
  module object types with no scalar target fields. The fixture module
  uses the registry premises in `assurance_premises`. A node tuple is
  `[repo, local_id, type]`. Its canonical address follows the request
  encoding. An edge tuple is `[source_node, target_node_or_address, family,
  path, span, fields, interval?]`; the source node's member supplies repo and
  revision. The fixture edges have declared confidence unless the case's
  `verification` object attaches a native producer key by edge label. An absolute target
  address absent from `nodes` is dangling. The fixture supplies spans directly
  as extraction data. The synthetic revision ids are opaque engine snapshot
  pins.
- Start each request from `query`. Replace its top-level fields with
  `override` and append `add_members`, if present. Expand `seeds` from node
  labels, leaving literal inputs verbatim. Omit unavailable members from
  the loaded input, and use the absent-corpus form when none remain.
  Each label in optional `duplicate_nodes` adds a second document at
  that qualified id in the loaded inventory. Expand `steps` by dictionary
  lookup. With `reverse_input`, also run a second time with the seed,
  member, module-family and edge input orders reversed and compare bytes.
- A path dictionary entry is `[root_node, [[step_label, edge_label], ...]]`.
  Expand each hop to its step name and direction, occurrence, and reached
  address according to direction. A record tuple is
  `[kind, path_label, producer, record_id, record_revision, outcome,
  options?]`. Build the binding from the expanded witness and current
  request premises, then apply any replacement fields in `options.binding`.
  The record defaults to state `current` and uses `assurance_premises` for
  Quoin or null for other producers. Explicit `options.state` or
  `options.premises` replaces that default. Supply only the records listed
  in a case's `evidence.records`.
- For `expect`, compare the status, expanded ordered paths, and ordered
  joined records for each path. Paths omitted from `joins` have an empty
  evidence array. Each gap tuple is
  `[code, repo, step_name, edge_label, reference, path_label, record_label?]`.
  Expand occurrence and path labels when present and use the native key
  of any record label for `evidence_ref`. Omitted `gaps` and `truncation`
  mean empty arrays. Compare the report's other fields to the effective
  request premises and report schema. For `expect_error`, compare the full
  typed error object and require the absence of a report.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-103-AC-1 | Qualified forward and reverse queries preserve exact occurrence witnesses, including both diamond branches, independent parallel edges, ordered named steps and seed-only results. Reordering seeds, members and edges preserves the report bytes; the query never reparses a source. | Test |
| FR-103-AC-2 | T7 diagnostic paths carry vibration to the historian and supplier, excluding commands. The vendor's declared permission edge is traversable from 09:00 inclusive to 11:00 exclusive UTC. Its 09:00 decision joins only at 09:00. An otherwise identical query at 10:00 retains the path and requires a separately bound decision. At 09:00 a supplied observation joins independently, and the same reachable path without the observation reports its absence as an evidence gap. | Test |
| FR-103-AC-3 | Clinician and support cases return their separate decision witnesses. The supplied denied support attempt and executed clinician read retain their distinct producer outcomes. An exact-bound stale allow and an unavailable observation each emit their specific evidence gap and leave the required kind missing. | Test |
| FR-103-AC-4 | Bare colliding seeds return sorted qualified candidates. A qualified id duplicated within a member blocks both seed and hop traversal. An unavailable member or dangling edge yields a named gap. An entirely unavailable corpus returns one gap per member, while an invalid policy or seed syntax still fails the request. Reused reverse steps report unresolved occurrences against the qualifying step names. | Test |
| FR-103-AC-5 | A cycle is pruned per branch and step while alternative witnesses survive. Each reached cap emits its token only if it suppresses work or a result. A work cutoff between the first and second sibling retains the completed first witness. Definitively empty and incomplete empty reports have different status. | Test |
| FR-103-AC-6 | An unknown policy version, undeclared family, or forbidden direction yields the specified typed error. A same-key occurrence conflict blocks even the copy satisfying the time and type filters. An edge below the confidence floor yields a gap, and the same edge with qualifying producer verification propagates. Partial and stale sources remain explicit in output. | Test |
| FR-103-AC-7 | Exact joins retain source and native record versions across Quire, Quoin, Filament and Dossier. Independent mismatches in scope, source revision, as-of time, policy, path or Quoin export or module premises leave a gap. Same-id native conflicts from two producers yield two independently addressable gaps. | Test |
| FR-103-AC-8 | The machine-readable [conformance vectors](../assets/path-query-v1-vectors.json) can be consumed as test data without any domain-specific behavior in the traversal engine. | Test |
| FR-103-AC-9 | A loaded corpus with a located relationship row and YAML relationship of the same verb and target yields two witnesses with their full original byte spans. A malformed row and a dangling cross-repository row survive loading as nontraversable occurrences. Module-mapped metadata supplies filtering, validity and verification without reparsing. | Test |
| FR-103-AC-12 | (PLAT-2901) A member with a document that repeats a frontmatter key is `partial`. | Test |
| FR-103-AC-13 | A member with a document file that is empty or holds only white space, wherever it stands, or with a file of prose without a frontmatter block in a record folder, gives a `partial` report with one `partial_source` gap that names it, also when nothing else of the member was loaded. A `README.md` with text, prose outside every record folder, and a file that the model's `exclude` matches give none. | Test |
| FR-103-AC-10 | An integer outside the signed 64-bit range, an unknown required evidence kind, or a malformed binding returns `invalid_request` with the exact offending JSON Pointer. | Test |
| FR-103-AC-11 | A member with an unclosed frontmatter block, with a file that has no block and states an id, with a document that the caller reported as not read, with a linked document or directory, with a document of an unknown type (FR-024-AC-15), or with a `relationships` entry that cannot be read gives a `partial` report with one `partial_source` gap per path, also when the request and the snapshot claim complete coverage. The same member with every document read gives none, and so does one walked below its repository root whose only unread file the model's `exclude` matches. | Test |

## Dependencies

- [FR-027](./FR-027-whole-spec-query-api.md), [FR-085](./FR-085-cross-repository-edge-resolution.md),
  [FR-096](./FR-096-flow-rules.md) and [FR-100](./FR-100-record-identity.md).
- Quoin's [read-only evidence graph analysis](ix://agent-ix/quoin/spec/functional/FR-062)
  preserves exact accepted source and module premises when joining audit evidence.
- [quire-cli FR-050](ix://agent-ix/quire-cli/spec/functional/FR-050) owns
  the caller-facing invocation, rendering and exit codes.
