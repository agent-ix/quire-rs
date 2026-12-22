---
id: FRR-004
title: "PROPOSED by an agent, not decided: quire-rs supplier not-high process-risk ratings"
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

# Proposed quire-rs supplier not-high process-risk ratings

## Rationale

**Proposed by an agent, not decided.** No person has accepted these ratings. A
person has to confirm, change or reject them before anything relies on them.
Under IU-001, neither feature below appears to claim a verification, trace,
discharge, or approval result itself.

## Feature-specific reasons

| Feature | Proposed reason |
|---|---|
| FR-101 | a crosswalk maps clauses for reading, and the engine derives no binding, discharge or compliance value from it. |
| FR-102 | a clause text overlay changes what a person reads and takes no part in evaluation, diff or publishability. |

## Assurance activities

| Activity | Acceptance criterion |
|---|---|
| Inspect the crosswalk module's public API for any binding, discharge or compliance result. | FR-101-AC-8 |
| Run the focused acceptance check for FR-102: inspect that an applied overlay leaves the binding report unchanged. | FR-102-AC-5 |
