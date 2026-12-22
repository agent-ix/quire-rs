---
id: FRR-003
title: "PROPOSED by an agent, not decided: quire-rs supplier high process-risk ratings"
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

# Proposed quire-rs supplier high process-risk ratings

## Rationale

**Proposed by an agent, not decided.** No person has accepted these ratings. A
person has to confirm, change or reject them before anything relies on them.
Under IU-001, each feature below appears able to produce a false verification,
trace, discharge, or approval claim itself.

## Feature-specific reasons

| Feature | Proposed false-claim reason |
|---|---|
| FR-100 | record identity decides which record a reference names, so an error can report a trace to the wrong record as resolved. |
| FR-103 | path queries can return a path witness or evidence join that the corpus does not justify. |

## Assurance activities

| Activity | Acceptance criterion |
|---|---|
| Run the focused acceptance check for FR-100: inspect how a reference resolves to the record with its local id and how its target kind is checked. | FR-100-AC-5 |
| Run the focused acceptance check for FR-103: inspect that mismatched joins leave a gap in the focused fixture result. | FR-103-AC-7 |
