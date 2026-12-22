---
id: FRR-003
title: "Decided by an AI agent as delegate of the owner, reviewed by no person: quire-rs supplier high process-risk ratings"
type: FeatureRiskRating
scope: supplier
rating: high_process_risk
status: proposed
relationships:
  - target: ix://agent-ix/quire-rs/IU-001
    type: uses_intended_use
  - target: ix://agent-ix/quire-rs/FR-100
    type: rates_feature
  - target: ix://agent-ix/quire-rs/FR-103
    type: rates_feature
---

# quire-rs supplier high process-risk ratings, decided by an AI agent as delegate of the owner

## Rationale

**Decided by an AI agent, the program's coordinator, as delegate of the owner.
No person has reviewed these ratings, and the owner can change any of them.**
The record keeps `status: proposed` and names no rater, because the record type
reserves `accepted` and `rated_by` for a person's signed acceptance.

Under IU-001, each feature below can produce a false verification,
trace, discharge, or approval claim itself.

## Feature-specific reasons

| Feature | False-claim reason |
|---|---|
| FR-100 | record identity decides which record a reference names, so an error can report a trace to the wrong record as resolved. |
| FR-103 | path queries can return a path witness or evidence join that the corpus does not justify. |

## Assurance activities

| Activity | Acceptance criterion |
|---|---|
| Run the focused acceptance check for FR-100: inspect how a reference resolves to the record with its local id and how its target kind is checked. | FR-100-AC-5 |
| Run the focused acceptance check for FR-103: inspect that mismatched joins leave a gap in the focused fixture result. | FR-103-AC-7 |
