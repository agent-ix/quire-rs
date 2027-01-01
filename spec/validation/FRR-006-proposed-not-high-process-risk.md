---
id: FRR-006
title: "Proposed by an AI agent, reviewed by no person: quire-rs supplier not-high process-risk ratings"
type: FeatureRiskRating
scope: supplier
rating: not_high_process_risk
status: proposed
relationships:
  - target: ix://agent-ix/quire-rs/IU-001
    type: uses_intended_use
  - target: ix://agent-ix/quire-rs/FR-106
    type: rates_feature
  - target: ix://agent-ix/quire-rs/FR-107
    type: rates_feature
  - target: ix://agent-ix/quire-rs/FR-108
    type: rates_feature
  - target: ix://agent-ix/quire-rs/FR-109
    type: rates_feature
  - target: ix://agent-ix/quire-rs/FR-110
    type: rates_feature
  - target: ix://agent-ix/quire-rs/FR-111
    type: rates_feature
  - target: ix://agent-ix/quire-rs/FR-112
    type: rates_feature
---

# quire-rs supplier not-high process-risk ratings, proposed by an AI agent

## Rationale

**Proposed by the AI agent that wrote this record. No person has reviewed or
accepted these ratings, and the owner can change any of them.** The record keeps
`status: proposed` and names no rater, because the record type reserves
`accepted` and `rated_by` for a person's signed acceptance.

Under IU-001, no feature below claims a verification, trace, discharge, or
approval result itself. FR-107 to FR-112 compare what documents state and report
findings, as FR-091 does, which [FRR-002](./FRR-002-security-reporting.md) rates
the same way.

## Feature-specific reasons

| Feature | Reason |
|---|---|
| FR-106 | evidence kinds state which facts a record holds a value for; the engine derives no discharge from it, and a consumer decides what the record means for a clause. |
| FR-107 | a field limit compares two stated amounts or times and reports the one above its limit; it awards no result to a record within it. |
| FR-108 | row order compares the order a table states with the links between the records it lists, and changes no link or coverage result. |
| FR-109 | link agreement compares the subjects that linked records name and reports a mismatch; it neither adds nor removes a link. |
| FR-110 | row names compare names with the rows of a table in the same document, and a name is text and no trace. |
| FR-111 | a single owner compares the values that records list under different documents and reports a shared one; no record is verified by it. |
| FR-112 | described fields compare the links of a record with those of the field it describes and report a difference; no link is added or removed. |

## Assurance activities

| Activity | Acceptance criterion |
|---|---|
| Run the focused acceptance check for FR-106: inspect that a place with `is` is filled only by one of its values. | FR-106-AC-8 |
| Run the focused acceptance check for FR-107: inspect that a measure above the linked amount is reported and one equal to it is not. | FR-107-AC-1 |
| Run the focused acceptance check for FR-108: inspect that a part ordered before a part it needs is reported. | FR-108-AC-2 |
| Run the focused acceptance check for FR-109: inspect that a linked record about another subject is reported. | FR-109-AC-1 |
| Run the focused acceptance check for FR-110: inspect that a name without a row is reported at its line. | FR-110-AC-2 |
| Run the focused acceptance check for FR-111: inspect that a value listed under two owners is reported once. | FR-111-AC-1 |
| Run the focused acceptance check for FR-112: inspect that a record with another label than its field is reported. | FR-112-AC-1 |
