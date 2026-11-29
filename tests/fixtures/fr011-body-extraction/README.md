# FR-011 body-extraction parity corpus

Inputs and expected outputs for the FR-011-AC-5 parity sweep over the five
`spec-objects-*` modules.

- `modules/<module>/manifest.yaml` declares the `body_extraction` DSL of each
  object type.
- `modules/<module>/generated/parity_<type>.md` is a minimal Markdown input that
  supplies a concrete value for every locator of that DSL.
- `python-reference-records.json` holds the records an independent Python Tier-2
  evaluator (`filament_parser.tier2.extract_tier2`) produces for those inputs.
  To produce them, `under_section` was mapped to that evaluator's
  `after_heading`, section headings were flattened for its AST lookup, the first
  fallback locator was used, and `assert` facets were omitted because they do not
  affect extraction.

`tests/fr011_reference_parity.rs` compares `ExtractionResult.records` for every
DSL with those reference records. It compares extraction only, before any schema
validation.
