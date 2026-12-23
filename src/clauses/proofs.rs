//! Bounded proof of how clause outcomes combine (NFR-022).

use super::{combine_all, combine_any, BindingOutcome, BindingReason};
use ix_trace_rs::trace;

const TERMS: usize = 3;

fn any_outcome() -> BindingOutcome {
    match kani::any::<u8>() % 3 {
        0 => BindingOutcome::Binding,
        1 => BindingOutcome::NotBinding,
        _ => BindingOutcome::Unresolved,
    }
}

/// One evaluated term. As in the evaluator, only an unresolved one has a reason.
fn term(outcome: BindingOutcome) -> (BindingOutcome, Vec<BindingReason>) {
    let reasons = match outcome {
        BindingOutcome::Unresolved => vec![BindingReason {
            code: String::new(),
            dimension: None,
            message: String::new(),
        }],
        _ => Vec::new(),
    };
    (outcome, reasons)
}

/// For every list of up to three outcomes: `all` is not binding when a term is
/// not binding, else unresolved when a term is unresolved, else binding; `any`
/// is the same with binding and not binding exchanged. An unresolved result
/// keeps one reason per unresolved term.
///
/// Not covered: longer lists, and what the reasons say.
#[trace("FR-073-AC-3", "NFR-022-AC-1")]
#[kani::proof]
#[kani::unwind(5)]
fn an_unresolved_term_never_reads_as_decided() {
    let outcomes = [any_outcome(), any_outcome(), any_outcome()];
    let count: usize = kani::any();
    kani::assume(count <= TERMS);
    let conjunction: bool = kani::any();

    let terms = outcomes[..count].iter().map(|&outcome| term(outcome));
    let (result, reasons) = if conjunction {
        combine_all(terms)
    } else {
        combine_any(terms)
    };

    let (decides, otherwise) = if conjunction {
        (BindingOutcome::NotBinding, BindingOutcome::Binding)
    } else {
        (BindingOutcome::Binding, BindingOutcome::NotBinding)
    };
    let mut decided = false;
    let mut unresolved = 0;
    for &outcome in &outcomes[..count] {
        decided |= outcome == decides;
        unresolved += usize::from(outcome == BindingOutcome::Unresolved);
    }
    if decided {
        assert!(result == decides && reasons.is_empty());
    } else if unresolved > 0 {
        assert!(result == BindingOutcome::Unresolved && reasons.len() == unresolved);
    } else {
        assert!(result == otherwise && reasons.is_empty());
    }
    kani::cover!(
        decided && unresolved == 2,
        "a decided term beside unresolved ones"
    );
    kani::cover!(!decided && unresolved == 3, "every term unresolved");
    kani::cover!(count == 0, "no term");
}
