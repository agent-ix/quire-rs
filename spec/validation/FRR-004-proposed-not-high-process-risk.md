---
id: FRR-004
title: "Decided by an AI agent as delegate of the owner, reviewed by no person: quire-rs supplier not-high process-risk ratings"
type: FeatureRiskRating
scope: supplier
rating: not_high_process_risk
status: proposed
relationships:
  - target: ix://agent-ix/quire-rs/IU-001
    type: uses_intended_use
  - target: ix://agent-ix/quire-rs/FR-101
    type: rates_feature
  - target: ix://agent-ix/quire-rs/FR-102
    type: rates_feature
---

# quire-rs supplier not-high process-risk ratings, decided by an AI agent as delegate of the owner

## Rationale

**Decided by an AI agent, the program's coordinator, as delegate of the owner.
No person has reviewed these ratings, and the owner can change any of them.**
The record keeps `status: proposed` and names no rater, because the record type
reserves `accepted` and `rated_by` for a person's signed acceptance.

Under IU-001, neither feature below claims a verification, trace,
discharge, or approval result itself.

Both ratings below are based on the described behaviour. FR-101 was rated before it
was built, was withdrawn on 2026-12-26 and is now built. The rating is unchanged.

## Feature-specific reasons

| Feature | Reason |
|---|---|
| FR-101 | a crosswalk maps clauses for reading, and the engine derives no binding, discharge or compliance value from it. |
| FR-102 | a clause text overlay changes what a person reads and takes no part in evaluation, diff or publishability. |

## Assurance activities

| Activity | Acceptance criterion |
|---|---|
| Inspect the crosswalk module's public API for any binding, discharge or compliance result. | FR-101-AC-8 |
| Run the focused acceptance check for FR-102: inspect that an applied overlay leaves the binding report unchanged. | FR-102-AC-5 |
