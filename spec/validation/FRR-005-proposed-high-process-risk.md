---
id: FRR-005
title: "Proposed by an AI agent, reviewed by no person: quire-rs supplier high process-risk ratings"
type: FeatureRiskRating
scope: supplier
rating: high_process_risk
status: proposed
relationships:
  - target: ix://agent-ix/quire-rs/IU-001
    type: uses_intended_use
  - target: ix://agent-ix/quire-rs/FR-105
    type: rates_feature
---

# quire-rs supplier high process-risk ratings, proposed by an AI agent

## Rationale

**Proposed by the AI agent that wrote this record. No person has reviewed or
accepted these ratings, and the owner can change any of them.** The record keeps
`status: proposed` and names no rater, because the record type reserves
`accepted` and `rated_by` for a person's signed acceptance.

Under IU-001, the feature below can produce a false verification, trace,
discharge, or approval claim itself. It decides whether an FR-058 relation is
satisfied, and [FRR-001](./FRR-001-core-process-risk.md) rates FR-058 the same way.

## Feature-specific reasons

| Feature | False-claim reason |
|---|---|
| FR-105 | endpoint tests decide which linked records satisfy a required relation, so an error can report the relation complete when its only record is rejected or expired. |

## Assurance activities

| Activity | Acceptance criterion |
|---|---|
| Run the focused acceptance check for FR-105: inspect that a risk whose only controls are rejected or expired is reported, naming each with its reason. | FR-105-AC-5 |
