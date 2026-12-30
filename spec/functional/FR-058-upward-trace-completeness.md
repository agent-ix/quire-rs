---
id: FR-058
title: "Upward-Trace Completeness"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-026"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-057"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-069"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "implements"
    cardinality: "1:1"
---
# FR-058: Upward-Trace Completeness

## Description

[FR-049](./FR-049-verification-reference-integrity.md) and
[FR-050](./FR-050-declarative-coverage-computation.md) build **downward** coverage — FR → AC → TC
→ code — which answers *is what we wrote verified*. Nothing answers *is anything missing*, and
nothing operating over the existing spec text can: a requirement nobody wrote leaves no trace to
follow.

**Upward tracing is the only analysis class that finds a missing requirement.** A functional
requirement with no upstream need is a feature nobody asked for. A stakeholder requirement with no
downstream implementation is a need nobody built. Both are invisible to every check that starts at
a document and walks down, and both are ordinary findings once the graph is read in the other
direction.

This FR adds a corpus check pack over the edge set [FR-026](./FR-026-intra-spec-reference-resolution.md)
already resolves. It is **not** a new model: no new walk, no new index, no second graph.

### The declaration

Nothing about the chain is engine knowledge. `quire-rs` SHALL read the contract from the active
module's declared `traceability.required_relations`, each entry naming:

| Field | Meaning |
|---|---|
| `name` | The declaration's own name, reported in the finding |
| `from` | Archetype whose documents carry the obligation |
| `edges` | Accepted verbs — **any one** satisfies the relation |
| `to` | Accepted archetypes at the other end; empty means any document |
| `direction` | `outgoing` (the `from` document is the source) or `incoming` (it is the target) |
| `check` | The `<check>` half of the `trace:<check>` severity key ([FR-057](./FR-057-corpus-check-severity.md)) |
| `exclude` | Scope-relative globs exempt from this relation |
| `where` | Optional. Narrows the obligation to `from` documents whose frontmatter `field` holds one of the declared `values` |
| `unless` | Optional. Exempts the `from` documents whose frontmatter `field` holds one of the declared `values` |
| `when_any` | Optional. Narrows the obligation to `from` documents that have an edge matching at least one declared condition: `verb`, `direction`, and `other` kinds |
| `to_where` | Optional. Narrows which documents at the other end satisfy the relation to those whose frontmatter `field` holds one of the declared `values` |
| `to_require` | Optional. Endpoint tests every counterpart must pass to satisfy the relation: `none_of` a value, or `in_effect` on the evaluation date ([FR-105](./FR-105-linked-record-conditions.md)) |
| `every` | Optional, `true` or `false` (the default). `true`: each linked document of a `to` kind must pass `to_where` and `to_require`, not only one |
| `record_keys` | Optional. A non-empty list of record key names the two-way report ([FR-084](./FR-084-two-way-relation-coverage-report.md)) carries from each document's composed record; absent means no record is carried |

A rule that must combine several far-end conditions is not a `required_relations` entry; it is a `flow_rules`
declaration ([FR-096](./FR-096-flow-rules.md)), which reuses this FR's edge resolution and `trace:<check>` keys.
A single far-end field condition on the satisfying edge is `to_where`, below.

**Direction is why this is one declaration and not two checks.** "Every FR traces to a need" and
"every need is implemented" are the same edge read from opposite ends, so they are one type with a
direction rather than two engine checks that can drift apart.

The engine SHALL know no archetype name, no verb, and no chain. A module that declares
`from: hazard, edges: [mitigated_by], to: [FR], direction: outgoing` gets hazard-coverage checking
from the same code — which is how `agent-ix/spec-objects-security#5` becomes manifest data instead
of a second engine FR.

`traceability.acyclic_edges` names verbs that MUST NOT form a cycle. A requirement that
transitively refines itself states nothing, and no per-document check can see it because the defect
is a property of the graph. Each cycle SHALL be reported **once**, keyed on its smallest member, so
a three-node cycle is one finding rather than three.

The graph the check walks is every edge over the verb, however it is authored ([Edges authored as
rows](#edges-authored-as-rows)), so a hierarchy authored as typed rows, such as units naming their
parent unit, SHALL be checked as a hierarchy authored in frontmatter is. A row whose target is not
loaded leaves the corpus and closes no cycle. A cycle through two repositories is reported once, its
path naming each node by repository.

### Edges authored as rows

A module can have a document state its links as rows of its `## Relationships` table (FR-076) and refuse
the same link in frontmatter. A declaration that read frontmatter alone would report such a document as
having no link, or find nothing to check. So every declaration that names verbs SHALL read both forms as
one set of edges: `required_relations` with its `when_any`, `acyclic_edges`, the hops of
[FR-091](./FR-091-ordered-field-consistency.md) and the links of [FR-107](./FR-107-field-limits.md),
[FR-108](./FR-108-row-order.md), [FR-109](./FR-109-link-agreement.md),
[FR-111](./FR-111-single-owner.md) and [FR-112](./FR-112-described-fields.md). The
[FR-084](./FR-084-two-way-relation-coverage-report.md) report and the FR-068 assurance availability read
the same set.

A link column of the typed `## Properties` table ([FR-075](./FR-075-model-feature-extraction.md), CR-002)
states one edge for each item of a cell, from the document that holds the field, and SHALL be read with that
set (PLAT-3330).

- Rows are read from a document whose object type belongs to a semantic module that declares the
  `relationships` mapping, in every posture. A table of any other document states no edge.
- A row is an edge from its document, over its `Verb`, to its `Target`, looked up as a frontmatter target
  is, in another corpus member too (FR-085). A `Target` that names no loaded document is a dangling edge.
- Whether the row is well formed, and its target of an allowed kind, is what document validation
  reports; the edge is read either way, as a frontmatter edge is. A row with a blank `Verb` or `Target`
  states no edge.
- A `Target` is one bare id or one `ix://` address. Anything else, such as two addresses or a web
  address, is a dangling edge under the whole text.
- Headers, `Verb` and `Target` are read without code and emphasis marks. A row that a blank line or a line
  of text has cut off from its table is read under that table's columns.
- One link stated in both forms is one edge.

`flow_rules` ([FR-096](./FR-096-flow-rules.md)) read the same rows and link columns. The corpus edge set
of [FR-026](./FR-026-intra-spec-reference-resolution.md) is unchanged and holds no row.

### Narrowing the obligation by a field value

`from` selects by kind, and some obligations belong to only part of a kind. The reverse rule "every
security- or safety-classified requirement traces to an upstream threat or hazard, else it is
unjustified scope" applies to the `NFR` documents whose `quality_attribute` is `security`
or `safety`, not to every NFR. An optional `where` on a relation expresses that:

```yaml
required_relations:
  - name: security-safety-nfr-needs-upstream-hazard
    from: NFR
    where: { field: quality_attribute, values: [security, safety] }
    edges: [mitigates]
    to: [threat, hazard]
    direction: outgoing
    check: unjustified-classified-nfr
```

`where` is a mapping of exactly two keys: `field`, one frontmatter key name, and `values`, a
non-empty list of accepted values. The engine knows neither: the manifest names the field and the
values, exactly as it names `from` and `edges`. A relation without `where` obliges every `from`
document, as before.

**How the field is read.** The engine reads the top-level frontmatter key `field` of each `from`
document, the same frontmatter source [FR-082](./FR-082-coverage-matrix-criticality.md)
reads `criticality` from. A document is **selected** when that value is a string equal to one of
`values`, comparing after trimming whitespace and ASCII case folding — the comparison
[FR-049](./FR-049-verification-reference-integrity.md)-AC-13 applies to kind values. A document is
**not selected**, and yields no finding of any kind, when the field is absent, null, empty, not a
string, or a string outside `values`. Not being selected is not a defect: a document outside `values` is correctly out of scope, and the
engine SHALL NOT call an unlisted value wrong. The engine holds no list of permitted values; the
vocabulary comes from the `from` archetype's frontmatter schema, read the way
[FR-059](./FR-059-declared-vocabulary-coverage.md) reads a field's `enum`.

**A declaration that selects nothing reports itself.** A misspelt `field` or `values` entry
selects zero documents and silently disables the relation, the same defect as a `from` naming a
kind nothing has. So a relation with `where` SHALL report under
`trace:undeclared-relation-vocabulary` when `field` is neither a property of the `from`
archetype's frontmatter schema nor carried by any `from` document, or when a `values` entry is
outside that field's schema `enum` and held by no `from` document, both comparisons using the trim and ASCII case folding rule above. Either condition alone makes
the field or entry live. When the schema declares no `enum` for the field, `values` entries are
not checked, because nothing then says what a misspelling is.

**What `where` narrows.** Only the obliged side. It selects which `from` documents carry the
obligation. It does not filter the documents at the other end of the edge, which remain governed
by `edges`, `to` and `direction` alone, and `direction: incoming` still means the selected
document is the edge's target. The order of selection is `from` kind, then `where`, then
`exclude`: a document that `exclude` exempts is exempt whether or not `where` selects it. The
dead-vocabulary rule below is unchanged, and still tests `from` alone.

**Posture and severity.** `where` adds no severity of its own. A finding from a relation with
`where` is the relation's `trace:<check>` finding, advisory by default under both `Okf` and
`Strict` like every finding here, and tunable through the same FR-057 registry key.

**The finding names the selection.** A finding from a relation with `where` names the document,
the declaration, and the selector: the field, and the value the document holds as authored. A
reader sees that an NFR is reported *because* it is classified `security`, rather than being
handed a bare "has no edge" for a document that looks unrelated to the rule.

### Exempting by a field value

`where` obliges only the documents that hold a value, so a document that states nothing escapes. Some
obligations hold for a whole kind except one stated case: every device needs a passed trial, but a
device that is still planned does not. An optional `unless` on a relation says so:

```yaml
required_relations:
  - name: device-has-trial
    from: device
    unless: { field: lifecycle, values: [planned] }
    edges: [tries]
    to: [trial]
    direction: incoming
    check: untried-device
```

`unless` has the shape of `where` and is validated and compared by the same rules. A `from` document is
**exempt**, and yields no finding of the relation, when its `field` is a string equal to one of
`values`. Any other document stays obliged, one whose `field` is absent, null, empty or not a string
included.

`unless` narrows only the obliged side, as `where` does. The order of selection is `from` kind, then
`where`, then `unless`, then `when_any`, then `exclude`, and one relation may declare them all. The
FR-084 report and the FR-068 assurance projection leave out the same documents as the finding. A
`field` or a `values` entry that nothing has reports under `trace:undeclared-relation-vocabulary` by the
rule for `where` above. A finding from a relation with `unless` names the `unless` field and values and
the document's own value (`absent` when it has none), so a misspelt value is seen beside the finding it
causes. A malformed `unless` drops its relation alone, naming the relation and `unless`. So does one that,
for the same `field` as `where`, holds each of the values of `where`: every selected document would be
exempt, and the relation would oblige none.

### Selecting record keys to carry (PLAT-1441)

`record_keys` is an allow-list of record key names. It has no effect on which documents are
obliged or on satisfaction; it only tells the FR-084 report which keys of a document's composed
record ([FR-069](./FR-069-semantic-module-contract-at-load.md)) to carry. The engine knows no key
name: the manifest names each one, exactly as it names `from` and `edges`.

At module load the engine SHALL refuse a relation whose `record_keys` is empty, holds a blank or
repeated name, or names a key that is not a property of the resolved `data_schema` of any endpoint
archetype of the relation (`from`, and each archetype in `to`). The error names the relation and the
key. A key that only some endpoint archetypes declare is accepted: a document of another archetype
simply states no such key.

The engine SHALL refuse a `record_keys` that is not a list, naming the relation. A relation whose
`to` is `[]` (any document) has `from` as its only endpoint archetype, so each key is checked
against the resolved `data_schema` of `from` alone, and a key that only counterpart documents
declare is refused.

### Authored inverse verbs

For each verb `V` in its `edges`, a relation SHALL accept an edge authored with the counterpart
label `W` of `V` from the opposite end, reading the authored edge `(b, W, a)` as `(a, V, b)` before
`direction`, `to`, `exclude` and the dangling and kind-mismatch rules of
[FR-085](./FR-085-cross-repository-edge-resolution.md) apply. The counterpart is defined entirely by
the merged registry's inverse index ([FR-041](./FR-041-authorable-inverse-edges.md)-AC-1), so its
forward-key-wins and first-wins precedence carry over: `W` is the counterpart of `V` when the index
maps `W` to `V` (the declared inverse of `V`), or maps `V` to `W` (`V` is itself an inverse label, and
gains its forward verb). A verb the index relates to nothing has no counterpart. The counterpart
is always normalized, even when the relation lists both labels of a pair, so adding a verb to `edges`
never removes an edge a relation accepted. The relation SHALL count an edge between one pair once however
it is authored or listed, and its
[FR-084](./FR-084-two-way-relation-coverage-report.md) `linked` entry SHALL carry the **listed** verb
`V`, the accepted verb, not the authored one. The edge set still records edges as authored (FR-041);
only relation matching normalizes. The manifest declares the pair once, as vocabulary; the engine
knows no verb.

The reading is by the normalized edge, so the cases FR-085 leaves to the edge's direction follow it:

- A wrong-kind normalized source under an `incoming` relation leaves the relation unsatisfied and
  yields no `trace:target-kind-mismatch` (FR-085-AC-25), whichever end authored the edge.
- Under an `outgoing` or `either` relation, a normalized target outside a non-empty `to` yields one
  `trace:target-kind-mismatch`, naming the normalized source (the obliged document) and carrying that
  document's member as `repo` (FR-085-AC-19), the target as authored, and the listed verb.
- An inverse-authored edge `(b, W, a)` whose target `a` is absent is dangling like any edge: it
  satisfies a relation on `b` whose `to` is `[]`, is named as authored in the report's `dangling`
  list, and does not satisfy a relation whose `to` is non-empty.

### Edges to a criterion

An acceptance criterion is a row, not a document, so FR-026 resolves an edge to a criterion id as
`Dangling` (measured on main: `FR-001-AC-1` as an `ix://` target is a dangling reference). A design
element still realizes a criterion by an edge directly to the criterion's own id, an id already minted
as a trace target ([FR-049](./FR-049-verification-reference-integrity.md),
[FR-050](./FR-050-declarative-coverage-computation.md)). For **relation matching only**, an edge whose
target id is not a document id of the target's member, and is an id minted from exactly one document `D` of that member by a **criterion target**, a trace target named by an `obligations:` source (the `target:` field of [FR-053](./FR-053-obligation-record.md)),
SHALL be read as an edge to `D`, keeping the criterion id attached to the edge. A document id wins
over a minted criterion id of the same spelling; a criterion id minted by two documents of one member
stays dangling. The target's member is chosen as FR-085 chooses it, so `ix://o/b/FR-001-AC-1` is read
against the criteria member `o/b` minted. The engine parses no id shape and derives no document from a
prefix: the owner is the document the minted obligation belongs to. Resolution, the edge set and the
`Dangling` classification are unchanged, and a relation report does not list a read edge as
`dangling`. Which trace targets count is the module's declaration, not an engine name: only a target
named by an `obligations:` source, so an id minted by a trace target no such source names (for example a
test-case or requirement-document target) is never read this way. With no `obligations:` source no id
is minted for this purpose and every such edge stays dangling.

> **CR-416 note:** the first section and FR-058-AC-23 to AC-26 were added, and AC-2 now reads "a verb
> the declaration does not list, or the counterpart of one it lists". The original text matched
> only the verb as authored, so a requirement that authored the inverse of a listed verb toward a
> design element was reported as having no edge ([FR-086](./FR-086-design-element-join.md)).
> [FR-084](./FR-084-two-way-relation-coverage-report.md) follows unchanged: its `state` equals FR-058
> satisfaction, and its `linked` `verb` is the accepted (listed) verb it already names.
>
> **CR-417 note:** the second section and FR-058-AC-27 to AC-29 were added. Design elements realize
> criteria, and the only way to address a criterion is its own id, which resolution cannot find.
> The minting set is defined by the `obligations:` source's `target:` field because trace targets carry no kind and the engine may not name one. `#fragment` addressing was rejected because it would change FR-026 resolution for every
> fragment-bearing reference in the ecosystem.
>
> **CR-418 note (PLAT-1856):** A missing endpoint kind can make a `record_keys`
> declaration unexecutable. That failure drops only the affected relation and
> is surfaced with its module, relation, missing key and reason. Relation
> consumers report the drop before an empty-model condition, while unrelated
> declarations remain available for their own checks.

### Narrowing the obligation by an edge

Some obligations belong only to documents already used a certain way in the graph. "Every control
that mitigates a hazard, or that a risk estimate assumes, has an implementing requirement" applies
to those controls and not to every control in the bundle. `where` cannot say it, because it reads a
field of the `from` document and not its edges. An optional `when_any` on a relation does:

```yaml
required_relations:
  - name: control-has-requirement
    from: control
    when_any:
      - { verb: mitigates, direction: outgoing, other: [hazard, failure_mode] }
      - { verb: assumes, direction: incoming, other: [risk_estimate] }
    edges: [satisfies]
    to: [FR, NFR]
    direction: incoming
    check: control-without-requirement
```

`when_any` is a non-empty list of conditions. Each condition is a mapping of exactly three keys:
`verb`, one non-blank edge verb; `direction`, `outgoing` (the `from` document is the edge's source)
or `incoming` (it is the target); and `other`, a non-empty list of non-blank archetype names the
document at the other end must be one of. A `from` document is **in scope** when at least one
condition holds, that is when it has an edge of that verb in that direction to or from a **resolved**
document of one of the `other` kinds. A dangling edge, or an edge to a document of another kind,
does not hold a condition. A document in scope for no condition is out of scope and yields no
finding of any kind. The engine holds no verb, direction or kind of its own: the manifest names all
three.

`when_any` composes with `where` and `exclude` by intersection. The order of selection is `from`
kind, then `where`, then `unless`, then `when_any`, then `exclude`. It narrows only the obliged side, as `where`
does; `edges`, `to` and `direction` govern the satisfying edge alone, so an edge that puts a
document in scope is not thereby counted as satisfying the relation. A relation without `when_any`
selects exactly the documents it selected before. A relation naming an `other` kind that no module
declares and no document is reports under `trace:undeclared-relation-vocabulary`, as for `from` and
`to`. A malformed `when_any` fails at module load naming the relation and `when_any`.

### Narrowing the satisfying edge by its far end

`where` and `when_any` narrow the obliged `from` side. An optional `to_where` narrows the other end: it
has the shape of `where` (`{field, values}`, validated by the same rules) and is read from the frontmatter
of the document at the far end of the edge.

```yaml
required_relations:
  - name: residual-risk-has-post-control-estimate
    from: residual_risk
    edges: [estimates]
    to: [risk_estimate]
    to_where: { field: phase, values: [post_control] }
    direction: outgoing
    check: residual-without-post-control-estimate
```

An edge satisfies the relation only when its resolved counterpart is of an accepted `to` kind and its
frontmatter `field` is a string equal to one of `values` after trimming and ASCII case folding, as in
FR-058-AC-14. A counterpart whose `field` is absent, null or not a string does not satisfy it. The
counterpart is the document at the other end for every `direction`. `to_where` changes only which edges
satisfy: the obliged documents, `to` kind-mismatch findings and dangling-reference reporting are
unchanged, and a relation without `to_where` is unchanged. A malformed `to_where` fails at module
load naming the relation and `to_where`, and drops that relation only.

A finding from a relation with `to_where` names the `to_where` field and values and each counterpart of an accepted kind that it rejected, with the counterpart's value as authored (`absent` when it has none), so an unmet estimate phase is not read as a missing edge. The FR-084 report row and the FR-068 assurance projection use the same selection as the finding. With `to: []` a dangling edge never satisfies a relation that has `to_where`, so the report does not list it as a link.

### Asking it of every linked record

A relation is satisfied by one edge, so a document that links to one record that passes `to_where` and to
one that does not is not reported. Some rules hold for each link: a trial may name several devices, and
each must be one that is in use. `every: true` asks that:

```yaml
required_relations:
  - name: trial-names-devices-in-use
    from: trial
    when_any:                    # optional: only a trial that names a device
      - { verb: tries, direction: outgoing, other: [device] }
    edges: [tries]
    to: [device]
    to_where: { field: lifecycle, values: [installed, on_loan] }
    every: true
    direction: outgoing
    check: trial-of-idle-device
```

Under `every: true` the records that **count** are the loaded documents at the other end of an edge of the
relation whose archetype is in `to`; with `to: []` each loaded document counts. The relation is satisfied
when at least one record counts and each that counts passes `to_where` and every `to_require` test.

- **A record that counts and fails** is one finding on the `from` document. It names that document, the
  record, the verb, the field, and the value the record holds as authored (`absent` when it has none), or
  the reason `to_require` gives. A record linked by several edges is one finding. When there is such a
  finding, the document is not also reported as having no edge.
- **A document for which no record counts** is reported once, as without `every`, when the relation
  obliges it. A relation for documents that name a record at all has a `when_any` condition for the edge,
  as above. A relation without one asks for at least one record too. A condition reads the verb as
  authored, so where the record may state the declared inverse label instead, `when_any` holds a second
  condition for it.
- **A record of another archetype** does not count, so it needs no `field`, and the edge to it yields no
  `trace:target-kind-mismatch` from this relation. A trial that names a device and a site is held to the
  device alone. A relation without `every` over the same verb still reports the mismatch.
- **A record that is not loaded** does not count, because its archetype is not known. The reference is
  reported where a dangling reference is.

One relation thus says what otherwise takes two: a relation with `to: []`, so that a link to another
archetype is no mismatch, and a second one read from the device back to the trials that name it.

`every` changes neither the obliged documents nor the edges that are read. The
[FR-084](./FR-084-two-way-relation-coverage-report.md) row is `covered`, and the FR-068 availability
`Available`, exactly when the relation has no finding for the document. The row lists each record that
passes in `linked`, each that fails in `to_rejected`, and no `kind_mismatch`.

`every: false` is the same as no `every`. Module load drops the relation, naming it and `every`, when the
value is not `true` or `false`, and when `every: true` stands with neither `to_where` nor `to_require`:
each record would pass, so the key would ask nothing.

### Severity

Findings ship **advisory**, tunable per declaration through the FR-057 registry — the `check` token
is chosen by the module precisely so `trace:orphan-fr` and `trace:unimplemented-str` are separate
keys. Promotion to `error` requires a corpus sweep and is user-gated, as every check before it.

### What a dangling edge cannot do

An edge to a repository loaded into the same corpus is not dangling: [FR-085](./FR-085-cross-repository-edge-resolution.md) resolves it, and a resolved target outside `to` is a kind mismatch there rather than a silent non-match.

An edge whose target is absent from the bundle SHALL NOT satisfy a relation whose `to` is
constrained. The target is not loaded, so nothing can say what archetype it is, and accepting it
would let a typo satisfy the very requirement it broke. With `to: []` the verb alone is the
contract and a cross-repo edge counts — which is a reading a module opts into deliberately.

### Why a bad declaration must fail at load

Every other declaration in this model fails at load when it cannot be executed, and this one has a
sharper reason to: **its failure modes are quiet and plausible rather than obviously broken.**

A relation with `edges: []` accepts no verb, so nothing can satisfy it and *every* `from` document
is reported. On a real repository that is hundreds of findings against documents that are correctly
linked — a report that reads as a corpus-wide defect and sends someone to fix the specs. The mirror
image is just as bad: a `check` token that cannot form a `trace:<check>` severity key leaves the
relation running with a severity no `--severity` flag and no module override can ever name, so it
cannot be tuned or switched off. A blank verb in `acyclic_edges` walks a graph no edge matches, and
the cycle check silently covers nothing while reading as declared.

None of these is visible in the output. A check reporting everything and a check reporting nothing
both look like "no bug here" from the outside, and the only place they can be reported *against the
declaration that caused them* rather than against innocent documents is module load.

The `check` token is validated with `grammar::is_severity_key` — the same predicate the `--severity`
CLI parser uses — so the manifest and the command line accept exactly one vocabulary rather than
drifting into two.

### A declaration that cannot load drops itself, never the model

A declaration that cannot be executed is **dropped**; every other declaration of the selected
modules, and every other module, loads. Loading a module never fails as a whole because one of its
traceability declarations is bad: `TraceabilityModel::validate` reports the offending declaration and
the loader drops it, and the module's archetypes, edge types and other declarations stay loaded.

**The drop unit** is one declaration:

- one `required_relations` entry; two entries with one `name` in one module or across modules and different bodies drop both, as
  the name no longer identifies one relation, while identical entries merge to one, first-wins;
- one `acyclic_edges` entry; one `field_consistency` entry; one `required_fields` entry; one `vocabulary` entry; one
  `trace_tags` entry; one `vocabulary_coverage` entry; one `design_relations` entry;
- the model-level `exclude` list and the model-level `source_exclude` list, each as one declaration: a
  glob that does not compile drops its whole list, because an exclude list never partially filters
  ([FR-050](./FR-050-declarative-coverage-computation.md)-AC-25); the same holds for a relation's own
  `exclude`, whose bad glob drops the relation that carries it;
- the `status` vocabulary, as one declaration;
- one `flow_rules` or `remediations` entry;
- one retirement-vocabulary entry, one `trace_id_qualifiers` entry, one `trace_targets` entry, one
  `document_references` entry, one `carried_fields` entry;
- one `obligations` source;
- one archetype whose `frontmatter_schema_ref` cannot be resolved (its failure already names it; the
  other archetypes of the module load).

When the `traceability:` section of a manifest cannot be deserialized at all, the whole section is the
one declaration: it is dropped with one failure naming the module and the deserialization error, the
module contributes an empty model, and the module's archetypes and other sections load.

**Cascades.** A declaration that depends on a dropped one is itself unexecutable and is dropped,
each with its own failure naming the declaration it depended on:

- a flow rule naming a dropped remediation, or a relation or rule whose check depends on a dropped
  carried field;
- an `obligations` source whose `target` names a dropped `trace_targets` entry;
- a `document_references` entry whose `status_column` depends on the dropped `status` vocabulary;
- a `design_relations` entry naming a dropped relation;
- a remediation `sets` whose value the schema of another rule's subject does not admit drops that
  remediation for that rule only: the rule naming it is dropped and the remediation stays for the
  rules it fits.

**Any other kind.** A declaration kind `TraceabilityModel::validate` rejects that this list does not
name is dropped as one entry of that kind, or as the whole declaration when the kind is a single
value or list; it never fails the module or empties the merged model.

**Cross-module conflicts.** Where modules conflict and no declaration can be chosen, every
conflicting declaration is dropped and each failure names every other declaring module, in module
load order. The conflicts are: a `carried_fields` name declared with different keys; `trace_id_qualifiers`
prefixes that are not unique or overlap; a `flow_rules` or `remediations` name declared by more than
one module; a `required_relations` name declared by more than one module with different bodies (identical declarations merge to one, first-wins, as `carried_fields` do); a retirement-vocabulary
value that contradicts another module's vocabulary. All other declarations of those modules load.

**The load failure** is structured: besides the module, path and reason it carries the declaration
kind (for example `flow_rule`, `required_relation`, `carried_field`, `traceability_section`) and the
item name. The engine tells a declaration drop from any other load failure by that kind, never by
reading the reason text.

**The finding.** Bundle validation (`validate_bundle`, the view validation built on it and
`validate_corpus`) SHALL report one `trace:declared-model-dropped` error finding for each load
failure that carries a declaration kind, naming the module, the kind and the item. The path is the
module's `manifest.yaml`. Findings are ordered by module load order, then kind, then item. In
`validate_corpus` the findings are raised once for the corpus, not once per member. The finding is a
non-registrable bridged result in the sense of FR-057-CON-1: it is emitted without a pack, so no
severity entry applies; it is an error under both `Okf` and `Strict`; and a manifest or CLI severity
entry naming it is refused. The engine raises it from the registry's recorded failures, so every
caller that validates a bundle exits non-zero without reading the registry itself.

`quire validate` SHALL surface each load-time dropped relation as an error,
even when using structural document validation rather than `--okf`. A relation
report SHALL include an error for each dropped declaration and still compute
findings from every valid declaration that remains in the merged model. It
SHALL NOT replace the entire model with an empty one or suppress valid
relations' findings because another relation was dropped. When no relation
remains, the report SHALL name the dropped declaration and reason rather than
claiming that no module declared relations.

**Consumers of the model.** `quire coverage` and every other consumer that computes over the merged
model SHALL NOT compute silently over a model with dropped declarations: when any declaration was
dropped, `quire coverage` exits with the distinct non-zero exit of FR-050 and names each dropped
declaration on stderr, and no report is written.

### A declaration that names a kind nothing has

`edges: []` fails loudly. The opposite typo fails **silently**, and it is the worse of the two.

`from` selects documents by kind. A `from` naming a kind nothing has selects **zero** documents, so
the relation checks nothing at all. Measured on the fixture: changing `from: FR` to `from: FRR`
leaves a genuine orphan requirement unreported and the run comes back clean. One character disables
the check, and the result is indistinguishable from a bundle with nothing wrong.

So a relation naming a kind that **no loaded module declares and no document in the bundle is**
SHALL report itself. Either condition alone makes the kind live: a declared kind with no documents
yet is a contract waiting for content, and an undeclared kind that documents do use is a different
defect other checks already report.

This cannot be a load-time rule. `TraceabilityModel::validate` runs per module at manifest-parse
time, before the merge, and a relation legitimately names kinds another module contributes —
`from: hazard` in `spec-objects-safety` pointing `to: [FR]` from `spec-artifacts-iso`. The merged
registry and the walked bundle are both in hand only at validation.

**Verbs are deliberately excluded from this rule.** A first attempt checked `edges` against the
module's `edge_types` and immediately fired on the fixture's own working declaration, because a
single-module fixture declares no vocabulary of its own while still using `satisfies` correctly —
and [FR-041](./FR-041-authorable-inverse-edges.md)-AC-2 already permits verbs absent from
`edge_types`. That is a bad rule, not a bad fixture. A misspelt verb also fails loudly, which is the
case that needs no help.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-058-AC-1 | A document of the declared `from` archetype with no accepted edge is reported, naming the document and the declaration that asked for it; one that has the edge is not reported. | Test |
| FR-058-AC-2 | Any one of the declared `edges` satisfies the relation; a verb the declaration does not list, and is not the counterpart of one it lists, does not. | Test |
| FR-058-AC-3 | `direction: incoming` reports a document nothing points at over the accepted verbs — the same declaration read the other way. | Test |
| FR-058-AC-4 | A **dangling** edge does not satisfy a relation whose `to` is non-empty, so a typo'd target cannot satisfy the requirement it broke. | Test |
| FR-058-AC-5 | A cycle over a declared `acyclic_edges` verb is reported exactly once, naming the path; the finding is keyed on the cycle's smallest member so rotations collapse. | Test |
| FR-058-AC-6 | Each declared relation carries its own `trace:<check>` severity key, so mapping one `off` leaves its siblings reporting and mapping one `error` promotes only it. | Test |
| FR-058-AC-7 | Findings are advisory by default: a bundle whose only faults are upward-trace findings stays valid under both postures unless a module says otherwise. | Test |
| FR-058-AC-8 | A module declaring neither `required_relations` nor `acyclic_edges` produces byte-identical output to one that never heard of this FR. | Test |
| FR-058-AC-9 | Findings are ordered by document then id, and identical across runs over one bundle ([NFR-006](../non-functional/NFR-006-determinism.md)). | Test |
| FR-058-AC-10 | A declaration that cannot be executed fails at module load naming the offending entry, and the entry is dropped alone (FR-058-AC-38) for each of: no accepted `edges`; an empty `from`, `check`, `edges` or `to` entry; two relations of one name in one module with different bodies, which drops both and records one failure naming the module (identical entries merge to one with no failure); a `check` token that cannot form a `trace:<check>` severity key; an uncompilable `exclude` glob, which drops the whole relation carrying it; a blank verb in `acyclic_edges`. | Test |
| FR-058-AC-11 | A relation naming a document kind that no loaded module declares **and** no document in the bundle is reports itself under `trace:undeclared-relation-vocabulary`, naming the kind and the declaration. Verbs are deliberately **not** checked this way — an absent `edge_types` entry is legal (FR-041-AC-2) and a misspelt verb already fails loudly. | Test |
| FR-058-AC-12 | A relation with `where: {field: F, values: [V1, V2]}` reports a `from` document whose frontmatter `F` is `V1` or `V2` and which has no accepted edge; it does not report a selected document that has the edge, and it does not report a `from` document whose `F` is a string outside `values`, with or without the edge. | Test |
| FR-058-AC-13 | A `from` document whose field `F` is absent, null, empty, a number, a list or a mapping is not selected and yields no finding, and the run neither errors nor warns about it. | Test |
| FR-058-AC-14 | The field value matches after trimming whitespace and ASCII case folding, so ` Security ` selects against `values: [security]`; `values` entries match the same way, and a value that differs by more than case and surrounding whitespace is not selected. | Test |
| FR-058-AC-15 | `where` narrows only the obliged `from` side: with `direction: outgoing` and with `direction: incoming`, an edge to or from a document whose own `F` is outside `values` still satisfies the relation, and `to` is constrained exactly as without `where`. | Test |
| FR-058-AC-16 | A document that matches `where` and an `exclude` glob is not reported; a document that matches `where` and no glob is. | Test |
| FR-058-AC-17 | A relation naming a document kind that no module declares and no document is still reports under `trace:undeclared-relation-vocabulary` whether or not it carries `where`. | Test |
| FR-058-AC-18 | A relation with `where` reports under its own `trace:<check>` key, advisory by default: a bundle whose only faults are such findings stays valid under both `Okf` and `Strict`, and mapping the key to `error` or `off` through the FR-057 registry promotes or drops exactly those findings. | Test |
| FR-058-AC-19 | Module load rejects a `where` that cannot be executed, naming the relation and `where`, and drops that relation only: `where` not a mapping, `field` missing, blank or not a string, `values` missing, empty, not a list, or holding a blank or non-string entry, two `values` entries equal after trimming and ASCII case folding, and any key other than `field` and `values`. | Test |
| FR-058-AC-20 | A finding from a relation with `where` names the document, the declaration, the selector `field`, and the document's field value as authored; a finding from a relation without `where` is byte-identical to the pre-change text. | Test |
| FR-058-AC-21 | A relation without `where` selects exactly the documents it selected before this amendment, and over one bundle repeated runs of a relation with `where` yield identical findings in document-then-id order ([NFR-006](../non-functional/NFR-006-determinism.md)). | Test |
| FR-058-AC-22 | A relation with `where` reports under `trace:undeclared-relation-vocabulary`, naming the declaration and the entry, when `field` is neither a property of the `from` archetype's frontmatter schema nor carried by any `from` document, or when a `values` entry is outside that field's schema `enum` and held by no `from` document, where "outside" and "held" both compare after trimming and ASCII case folding as in FR-058-AC-14, so a `values` entry differing from an `enum` member only by case or surrounding whitespace is not reported; a field or entry that is live by either route yields no such finding, and a field whose schema declares no `enum` has its `values` unchecked. | Test |
| FR-058-AC-23 | Given a verb `V` declaring `inverse: W` and a relation listing `V` with `direction: incoming`, an edge authored `(a, V, b)` and an edge authored `(b, W, a)` each satisfy the relation for `b`; a document with neither is reported, and the same relation with `direction: outgoing` is satisfied for `a` by either spelling. | Test |
| FR-058-AC-24 | A relation listing only verbs the inverse index relates to nothing is byte-identical in output to before this amendment. A relation listing a verb that is itself an inverse label (`satisfies`, inverse of `satisfied_by`) gains its forward verb as counterpart; where two forward verbs declare one inverse, the index's first-wins entry is the only counterpart; a label that is a forward key is not read as an inverse. | Test |
| FR-058-AC-25 | A pair authored both ways yields one edge and one `linked` entry carrying the listed verb `V`. A relation listing only `V` and the same relation listing `V` and `W` accept the same edges and report the same documents: a document satisfied by `(b, W, a)` under `incoming` `V` stays satisfied after `W` is added to `edges`, and a pair counts once under either listing. | Test |
| FR-058-AC-26 | For an inverse-authored edge: under an `incoming` relation a wrong-kind normalized source yields no `trace:target-kind-mismatch` and leaves the relation unsatisfied; under an `outgoing` relation a normalized target outside a non-empty `to` yields one finding naming the normalized source, its `repo`, the target as authored and the listed verb; an edge to an absent document satisfies a relation with `to: []` (named in `dangling`) and does not satisfy one with a non-empty `to`. | Test |
| FR-058-AC-27 | Given a trace target named by an `obligations:` source that mints `X-AC-1` from document `X`, an edge whose target is `X-AC-1` satisfies a relation on `X` as an edge to `X`, keeps `X-AC-1` attached, is not listed as `dangling`, and leaves FR-026's classification of the edge `Dangling`. | Test |
| FR-058-AC-28 | A document whose id equals a minted criterion id takes precedence; a criterion id minted by two documents of one member stays dangling and is named as authored; an id minted by a trace target no `obligations:` source names (a test-case target, say) is never read as an edge to its document; with no `obligations:` source every such edge stays dangling. | Test |
| FR-058-AC-29 | In a two-member corpus, `ix://o/b/X-AC-1` is read against the criteria member `o/b` minted and is dangling when `o/b` holds no such criterion, even if member `o/a` mints it; the engine reads no id prefix (a fixture with neutral id spellings behaves identically). | Test |
| FR-058-AC-30 | A relation with `when_any` reports an in-scope `from` document that has no accepted edge and does not report one that has it. A `from` document is in scope when any one condition holds, so a document holding the first condition only, one holding the second only, and one holding both are each reported when unsatisfied. | Test |
| FR-058-AC-31 | A `from` document with no condition holding is never reported, with or without the satisfying edge. An outgoing condition is not held by an incoming edge of the same verb, and the reverse; an edge to a dangling target, or to a document outside `other`, holds no condition. | Test |
| FR-058-AC-32 | `when_any` composes with `where` and `exclude` by intersection: a document selected by `when_any` but outside `where`, or exempted by `exclude`, is not reported. | Test |
| FR-058-AC-33 | Module load rejects a `when_any` that cannot be executed, naming the relation and `when_any`: not a list, empty, a condition that is not a mapping, any key other than `verb`, `direction` and `other`, a missing key, a blank `verb`, a `direction` other than `outgoing` or `incoming`, and an `other` that is empty, not a list or holds a blank entry. | Test |
| FR-058-AC-34 | A relation without `when_any` selects exactly the documents it selected before; a relation with it reports under its own `trace:<check>` key, advisory by default, and its findings are identical across runs. | Test |
| FR-058-AC-35 | A relation whose `when_any` names an `other` kind that no module declares and no document is reports under `trace:undeclared-relation-vocabulary`, naming the declaration and the kind. | Test |
| FR-058-AC-36 | Module load rejects a `record_keys` that is empty, not a list, holds a blank or repeated name, or names a key that no endpoint archetype's resolved `data_schema` declares, naming the relation and the key; a key declared by only one endpoint archetype is accepted; for a relation with `to: []` only `from`'s schema is checked, so a key declared only by counterpart archetypes is refused. | Test |
| FR-058-AC-37 | A relation with `record_keys` selects, obliges and is satisfied by exactly the documents it did without it, and its `trace:<check>` findings are identical. | Test |
| FR-058-AC-38 | Two modules are selected: one declares `required_relations` entry `R` and a valid `carried_fields` entry; the other declares two `flow_rules` entries, `ok` (valid) and `bad` (a `subject` naming an archetype no selected module declares). Loading yields exactly one load failure, naming the second module and rule `bad`; `R`, the carried field and rule `ok` are present in the merged model. | Test |
| FR-058-AC-39 | For each drop unit listed above (`required_relations`, `acyclic_edges`, a relation's `exclude` glob (the whole relation is dropped), `flow_rules`, `remediations`, retirement vocabulary, `trace_id_qualifiers`, `trace_targets`, `document_references`, `carried_fields`, `obligations`, `field_consistency`, `required_fields`, `vocabulary`, `trace_tags`, `vocabulary_coverage`, `design_relations`, the model-level `exclude` and `source_exclude` lists, the `status` vocabulary, an archetype with an unresolvable `frontmatter_schema_ref`), one unexecutable declaration next to a valid one of the same kind loads the valid one, drops the bad one and records one failure naming it; no module fails to load. | Test |
| FR-058-AC-40 | For each cross-module conflict (carried-field keys, qualifier prefixes, flow-rule or remediation names, required-relation names with different bodies, retirement-vocabulary contradiction), every conflicting declaration is dropped, each failure names every other declaring module (with three declaring modules, two names), and the other declarations of those modules load. FR-090-AC-10 is one instance. Two modules declaring a required relation with one name and an identical body merge to one relation and record no failure. | Test |
| FR-058-AC-41 | On the AC-38 selection, `validate_bundle` reports exactly one `trace:declared-model-dropped` finding, naming the second module, kind `flow_rule` and item `bad`, with path the module's `manifest.yaml`, in error severity under both `Okf` and `Strict`; relation `R` still reports its own findings; `is_valid()` is false. A selection with no dropped declaration yields no such finding. `validate_corpus` over two members selecting those modules raises it once. | Test |
| FR-058-AC-42 | Mutation: with the drop confined to the offending declaration replaced by a reset of the merged model on a load failure, the AC-38 scenario fails, because `R` is absent from the merged model. | Test |
| FR-058-AC-43 | A registry or CLI severity entry mapping `trace:declared-model-dropped` to `off`, `warning` or `error` is refused, and the finding stays an error under both `Okf` and `Strict` for any other entry. | Test |
| FR-058-AC-44 | A load failure is told from a declaration drop by its declaration kind and item fields: a failure whose `reason` text matches a drop but carries no kind raises no finding, and one carrying a kind raises one whatever its `reason`. | Test |
| FR-058-AC-45 | A `traceability:` section that cannot be deserialized drops only that section with one failure naming the module; the module's archetypes load, its model is empty, and the finding is raised. | Test |
| FR-058-AC-46 | A flow rule naming a dropped remediation, an `obligations` source naming a dropped `trace_targets` entry, and a `document_references` entry whose `status_column` depends on a dropped `status` vocabulary, a `design_relations` entry naming a dropped relation, and a rule whose remediation `sets` value its subject's schema does not admit are each dropped with a failure naming the declaration depended on; the remediation stays for the rules it fits. | Test |
| FR-058-AC-47 | `quire coverage` over a selection with a dropped declaration exits with the distinct non-zero exit of FR-050, names each dropped declaration on stderr and writes no report. | Test |
| FR-058-AC-48 | With architecture, ISO and process modules loaded without security, each relation whose `record_keys` names a key absent from all loaded endpoint schemas is dropped alone and reported as an error naming its module, relation and missing key. Other relations remain in the merged model and report their own findings, including undeclared-kind findings; `quire validate` and `quire relations` surface the dropped declaration and still report valid relations, instead of returning success or claiming that no required relations are declared. | Test |
| FR-058-AC-49 | A relation with `to_where: {field: F, values: [V]}` is satisfied by an edge to a counterpart of an accepted kind whose frontmatter `F` is `V` after trimming and ASCII case folding, and is reported when its only accepted-kind counterparts hold another value, no `F`, or a non-string `F`; the same holds for `direction: incoming` and `either`, and `where` still narrows the obliged side. A relation without `to_where` is unchanged. | Test |
| FR-058-AC-50 | Module load rejects a `to_where` that is not a mapping of `field` and `values`, or whose `field` or `values` is missing, blank, empty or duplicated after folding, naming the relation and `to_where`, and drops that relation only. | Test |
| FR-058-AC-51 | A relation with `to_where` whose obliged document has only a rejected counterpart yields a finding naming `to_where`, the field, the accepted values, and each rejected counterpart with its value (`pre_control`, or `absent`), under `incoming` and `either`; a relation without `to_where` is byte-identical. | Test |
| FR-058-AC-52 | The FR-084 row `linked` and the FR-068 assurance availability honour `to_where` exactly as the finding does, so a row is never `covered` without a link nor `Available` where the finding reports; with `to: []` and `to_where`, an uncovered row lists no dangling link. | Test |
| FR-058-AC-53 | A loop of `## Relationships` rows over a verb in `acyclic_edges`, inside one repository or through two, is reported once as `cyclic-<verb>` with its path; the loop is reported under the OKF posture as under strict; the same rows as a tree, or a loop broken by a row that does not resolve, report nothing. | Test |
| FR-058-AC-54 | A document whose only link is a `## Relationships` row satisfies a `required_relations` entry over the row's verb, under `outgoing` for the row's document and under `incoming` for its target, in one repository and through two; without the row, or with its target not loaded, it is reported. The FR-084 row is `covered` and the FR-068 availability `Available` exactly when there is no finding. A row over the verb of a `when_any` condition puts its document in scope. | Test |
| FR-058-AC-55 | A hop or link of `field_consistency`, `field_limits`, `row_order` and `link_agreement` authored as a row is followed as one in frontmatter is, a row whose target is not loaded is reported where a dangling edge is, and a link stated in both forms yields one finding. The same table in a document of a module without the `relationships` mapping states no edge. | Test |
| FR-058-AC-56 | (PLAT-3330) An item of a link column of the typed `## Properties` table ([FR-075](./FR-075-model-feature-extraction.md), CR-002) is followed as a `## Relationships` row is: it satisfies a `required_relations` entry over its verb from either end, and an item whose target is not loaded satisfies nothing. The same table in a document of a module without the `field-links` mapping, a column whose verb the type does not allow, and a table under a heading other than `## Properties` state no edge. | Test |
| FR-058-AC-57 | A relation with `unless: {field: F, values: [V]}` does not report a `from` document whose `F` is `V` after trimming and ASCII case folding, with or without the edge; it reports one without the edge whose `F` is absent, null, empty, a list holding `V`, a non-string or another string. | Test |
| FR-058-AC-58 | `unless` composes with `where`, `when_any` and `exclude`: a document that `where` selects and `unless` exempts is not reported. The FR-084 report has no row and the FR-068 projection no subject for an exempt document. | Test |
| FR-058-AC-59 | A relation whose `unless` field is neither a property of the `from` archetype's frontmatter schema nor carried by any `from` document, or whose `unless` value is outside the field's schema `enum` and held by no `from` document, reports `trace:undeclared-relation-vocabulary` naming the relation, `unless` and the entry. | Test |
| FR-058-AC-60 | Module load rejects an `unless` that is null, is not a mapping of `field` and `values`, or whose `field` or `values` is missing, blank, empty or duplicated after folding, naming the relation and `unless`, and drops that relation only. | Test |
| FR-058-AC-61 | A finding from a relation with `unless` names the `unless` field, its values and the document's value as authored, or `absent`; a finding from a relation without it is unchanged. | Test |
| FR-058-AC-62 | Module load drops a relation, naming it and `unless`, when `where` and `unless` name one field and each value of `where` equals one of `unless` after trimming and ASCII case folding; a relation whose `unless` leaves a value of `where`, or names another field, is kept. | Test |
| FR-058-AC-63 | With `every: true`, a trial that names two devices, one whose `to_where` field holds a listed value and one whose field does not, yields exactly one finding, naming the trial, the second device, the field and its value as authored; two that fail yield one finding each, and one without the field is named with `absent`; a trial whose devices all pass yields none. Without `every`, or with `every: false`, the first trial yields none. | Test |
| FR-058-AC-64 | With `every: true`, a trial that names a passing device and a record of an archetype outside `to` that has no such field yields no `trace:<check>` finding and no `trace:target-kind-mismatch`; the same relation without `every` yields the mismatch. | Test |
| FR-058-AC-65 | With `every: true`, a trial that names no device, one that names only records outside `to`, and one that names only a device that is not loaded each yield one finding, that of a missing edge; with a `when_any` condition for the edge none of them does, and a second condition for the inverse label puts a trial that only a device names in scope. A trial that names a passing device and one that is not loaded yields none. | Test |
| FR-058-AC-66 | With `every: true`, a device linked by two verbs, or by frontmatter and by a row, yields one finding; the records are the same under `incoming`, under `either` and through the declared inverse label; a record that a `to_require` test excludes yields a finding with the field and the reason; a record of another loaded member is named by its repository; a finding keeps the text of `where` and `unless`. | Test |
| FR-058-AC-67 | Module load drops a relation, naming it and `every`, when `every` is null, a string, a number or a list, and when `every: true` stands with neither `to_where` nor `to_require`; the other relations load. `every: true` with either one loads. | Test |
| FR-058-AC-68 | For a relation with `every: true`, the FR-084 row of a document with a passing and a failing record is `uncovered`, lists the first in `linked`, the second in `to_rejected` and a record outside `to` nowhere, and the FR-068 availability is `Missing`; for a document whose records all pass they are `covered` and `Available`. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-058-CON-1 | Every field of `TraceabilityModel` SHALL survive both `is_empty` and the cross-module merge. Neither is an exhaustive `match`, so a field added to the struct and to nothing else compiles and is silently dropped — which is exactly what happened while building this FR, twice in one change. | Design | Test |
| FR-058-CON-2 | The engine SHALL contain no archetype name, verb, or direction belonging to any particular traceability chain. A second chain is a manifest entry, never a second check. | Design | Inspection |
| FR-058-CON-3 | The engine SHALL contain no frontmatter field name and no field value for `where`, `unless` or `to_where`. The manifest declares both, and the engine holds no enumeration of permitted values: any vocabulary it checks `values` against comes from the `from` archetype's frontmatter schema. | Design | Inspection |
| FR-058-CON-4 | The engine SHALL contain no verb, direction or archetype name for `when_any`; the manifest declares all three. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-026](./FR-026-intra-spec-reference-resolution.md) (the edge set this reads), [FR-057](./FR-057-corpus-check-severity.md) (the severity knob it ships behind), [FR-050](./FR-050-declarative-coverage-computation.md) (the declaration model it extends); the `filament-core-data` manifest schema (FR-149) that declares `required_relations` keys, which needs the `when_any` key (PLAT-1678)
- **Downstream**: `spec-objects-security#5` bidirectional hazard/threat coverage, which becomes declarations against this FR rather than engine code; [FR-084](./FR-084-two-way-relation-coverage-report.md) (the coverage report over these declarations); [FR-085](./FR-085-cross-repository-edge-resolution.md) (edges between repositories loaded into one corpus); [FR-086](./FR-086-design-element-join.md) (the design-element join over named relations); `spec-objects-safety` FR-302 (control completeness rules scoped by `when_any`); [FR-096](./FR-096-flow-rules.md) (`flow_rules`, which reuse the edge resolution and severity keys)
