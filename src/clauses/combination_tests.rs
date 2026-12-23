//! Every short list of term outcomes, through `all` and `any` (NFR-022).

use super::{combine_all, combine_any, BindingOutcome, BindingReason};
use ix_trace_rs::trace;

/// For every list of up to four term outcomes, for `all` and for `any`: one
/// deciding term decides, else one unresolved term leaves the result
/// unresolved with one reason for each such term, else the other value.
///
/// Not covered: longer lists, and what the reasons say.
#[trace("FR-073-AC-3", "NFR-022-AC-1")]
#[test]
fn an_unresolved_term_never_reads_as_decided() {
    use BindingOutcome::{Binding, NotBinding, Unresolved};
    let reason = || BindingReason {
        code: String::new(),
        dimension: None,
        message: String::new(),
    };
    let values = [Binding, NotBinding, Unresolved];
    let mut lists = vec![Vec::new()];
    let mut longest = lists.clone();
    for _ in 0..4 {
        longest = longest
            .iter()
            .flat_map(|list| {
                values.iter().map(|value| {
                    let mut list = list.clone();
                    list.push(value.clone());
                    list
                })
            })
            .collect();
        lists.extend(longest.clone());
    }
    assert_eq!(lists.len(), 121);

    for list in lists {
        let terms = || {
            list.iter().map(|outcome| {
                let reasons = (*outcome == Unresolved).then(reason);
                (outcome.clone(), reasons.into_iter().collect())
            })
        };
        let unresolved = list.iter().filter(|o| **o == Unresolved).count();
        for (result, decides, otherwise) in [
            (combine_all(terms()), NotBinding, Binding),
            (combine_any(terms()), Binding, NotBinding),
        ] {
            let expected = if list.contains(&decides) {
                (decides, 0)
            } else if unresolved > 0 {
                (Unresolved, unresolved)
            } else {
                (otherwise, 0)
            };
            assert_eq!((result.0, result.1.len()), expected, "{list:?}");
        }
    }
}
