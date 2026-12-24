---
id: FR-100
title: "Record identity: a local id and its ix:// address"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-024"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-025"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-026"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-038"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-076"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-085"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "traces_to"
---
# FR-100: Record identity: a local id and its ix:// address

## Description

This requirement is the one definition of record identity for Quire and for
every module and consumer built on it. Module specifications, templates and
schemas SHALL point here rather than define their own encoding.

A record has three separate parts of identity, and each has exactly one home:

| Part | Where it is written | Example |
|---|---|---|
| Repository | The corpus member it is loaded as: the member identity `<org>/<repo>` ([FR-085](./FR-085-cross-repository-edge-resolution.md)), or the bundle package | `acme/handbook` |
| Local id | The record's own frontmatter `id` ([FR-024](./FR-024-parallel-repo-walk.md)-AC-6) | `POL-007` |
| Type | The record's frontmatter `object`, or `type` when it has no `object` | `governance_policy` |

The record's **address** is `ix://<org>/<repo>/<id>`: its repository and its
local id, and nothing else. The type is not part of the address. Changing a
record's type does not change where it is found, and moving it to another
repository does not change its local id or its type.

- A record's frontmatter `id` SHALL be its local id: a name unique within its
  repository ([FR-025](./FR-025-spec-corpus-model.md),
  [FR-038](./FR-038-okf-bundle-validation.md) duplicate identity). It SHALL
  NOT be an `ix://` address.
- A reference names a record by its address `ix://<org>/<repo>/<id>`, or, in
  its own repository, by its bare local id. The reference grammar and
  resolution are [FR-026](./FR-026-intra-spec-reference-resolution.md),
  [FR-076](./FR-076-relationships-extraction.md) and
  [FR-085](./FR-085-cross-repository-edge-resolution.md); this requirement
  does not change them. A reference resolves by matching the address's last
  segment against local ids.
- The kind of a reference's target SHALL be checked against the target's type
  as the record states it, never against a segment of the reference.

### Refusing an address written as an id

A frontmatter `id` that begins with `ix://` (ASCII case ignored) names no
record any reference can reach: references resolve to local ids, and the whole
address is not one. Quire accepted such a record silently, and the only symptom
was that every reference to it dangled, far from the cause.

Bundle validation SHALL report such a document with the finding
`id-is-address` (pack `bundle`) at the document's path. The message SHALL name
the id as written, say that an `id` is the record's local id, and suggest the
address's last segment as the local id to write. The finding is a warning in
both postures unless [FR-057](./FR-057-corpus-check-severity.md) configures
`bundle:id-is-address`, like `bundle:duplicate-id`.

## Out of Scope

- The reference grammar, lowering and cross-repository resolution, which stay
  as FR-026, FR-076 and FR-085 specify them. A reference written with extra
  path segments, such as `ix://<org>/<repo>/spec/<class>/<id>`, still resolves
  by its last segment.
- Rewriting ids in authored files; Quire reads identity and never writes it
  during a load (FR-024).
- The durable `uuid`, which is a separate catalog identity (FR-024).

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-100-AC-1 | A bundle holding a document whose frontmatter `id` is `ix://acme/handbook/governance_policy/POL-007` yields exactly one `id-is-address` finding (pack `bundle`) at that document's path, a warning under `Strict` and under `Okf` when unconfigured. Its message contains the id as written and the suggested local id `POL-007`. | Test |
| FR-100-AC-2 | The check ignores ASCII case in the scheme: an id `IX://acme/handbook/POL-007` is reported the same way. | Test |
| FR-100-AC-3 | Control: a bundle whose documents have plain ids, including ids that contain `:` or `/` but do not begin with `ix://`, and a document with no `id`, yields no `id-is-address` finding. | Test |
| FR-100-AC-4 | FR-057 configuration of `bundle:id-is-address` to `error` moves the finding to the bundle report's errors. | Test |
| FR-100-AC-5 | A reference `ix://acme/handbook/POL-007` resolves to the record whose local id is `POL-007` in member `acme/handbook`, and its target kind is checked against that record's `object` or `type`, as FR-085 and FR-076 already require. | Inspection |

## Dependencies

- **Upstream**: [FR-024](./FR-024-parallel-repo-walk.md),
  [FR-025](./FR-025-spec-corpus-model.md),
  [FR-026](./FR-026-intra-spec-reference-resolution.md),
  [FR-038](./FR-038-okf-bundle-validation.md),
  [FR-057](./FR-057-corpus-check-severity.md),
  [FR-076](./FR-076-relationships-extraction.md) and
  [FR-085](./FR-085-cross-repository-edge-resolution.md).
- **Downstream**: [FR-103](./FR-103-versioned-path-queries.md), and the module
  specifications, templates and schemas that point here for record identity.
