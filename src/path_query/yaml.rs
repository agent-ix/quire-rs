use ix_trace_rs::implements;
use saphyr_parser::{Event, ScanError, Span};

/// Locate the sequence entries by YAML event spans while keeping yaml_serde's
/// already-loaded values authoritative. Collection ends in block style are
/// zero-width markers at the next item; they do not belong to this item.
#[implements("FR-103-AC-9")]
pub(super) fn relationship_spans(raw: &str) -> Option<Vec<[u64; 2]>> {
    let (yaml, _) = crate::parser::frontmatter::frontmatter_slices(raw)?;
    let offset = raw
        .len()
        .checked_sub(raw.strip_prefix('\u{feff}').unwrap_or(raw).len())?
        + if raw
            .strip_prefix('\u{feff}')
            .unwrap_or(raw)
            .starts_with("---\r\n")
        {
            5
        } else {
            4
        };
    let offsets: Vec<_> = yaml
        .char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(yaml.len()))
        .collect();
    let mut events = saphyr_parser::Parser::new_from_iter(yaml.chars());
    let (Event::StreamStart, _) = next(&mut events)? else {
        return None;
    };
    let (Event::DocumentStart(_), _) = next(&mut events)? else {
        return None;
    };
    let (Event::MappingStart(..), _) = next(&mut events)? else {
        return None;
    };
    loop {
        let (key, key_span) = next(&mut events)?;
        if matches!(key, Event::MappingEnd) {
            return None;
        }
        let wanted = matches!(&key, Event::Scalar(name, ..) if name == "relationships");
        node_end(&mut events, &key, key_span)?;
        let (value, span) = next(&mut events)?;
        if wanted {
            let Event::SequenceStart(..) = value else {
                return None;
            };
            return sequence_spans(&mut events, yaml, &offsets, span, offset);
        }
        node_end(&mut events, &value, span)?;
    }
}

type Parsed<'a> = Result<(Event<'a>, Span), ScanError>;

fn next<'a>(events: &mut impl Iterator<Item = Parsed<'a>>) -> Option<(Event<'a>, Span)> {
    events.next()?.ok()
}

fn node_end<'a>(
    events: &mut impl Iterator<Item = Parsed<'a>>,
    event: &Event<'_>,
    first: Span,
) -> Option<usize> {
    let mut last_nonempty = first.end.index();
    let mut nesting = usize::from(matches!(
        event,
        Event::SequenceStart(..) | Event::MappingStart(..)
    ));
    while nesting > 0 {
        let (event, span) = next(events)?;
        match event {
            Event::MappingStart(..) | Event::SequenceStart(..) => nesting += 1,
            Event::MappingEnd | Event::SequenceEnd => nesting -= 1,
            Event::DocumentEnd | Event::StreamEnd => return None,
            _ => {}
        }
        if span.start.index() < span.end.index() {
            last_nonempty = last_nonempty.max(span.end.index());
        }
    }
    Some(last_nonempty)
}

fn sequence_spans<'a>(
    events: &mut impl Iterator<Item = Parsed<'a>>,
    yaml: &str,
    offsets: &[usize],
    sequence: Span,
    offset: usize,
) -> Option<Vec<[u64; 2]>> {
    let sequence_start = *offsets.get(sequence.start.index())?;
    let flow = yaml.as_bytes().get(sequence_start) == Some(&b'[');
    let indent = yaml.get(..sequence_start)?.rsplit('\n').next()?.len();
    let mut lower = sequence_start;
    let mut spans = Vec::new();
    loop {
        let (event, span) = next(events)?;
        if matches!(event, Event::SequenceEnd) {
            return Some(spans);
        }
        let child_start = *offsets.get(span.start.index())?;
        let end = *offsets.get(node_end(events, &event, span)?)?;
        let start = if flow {
            child_start
        } else {
            block_entry_start(yaml, lower, child_start, indent)?
        };
        let content = yaml.get(start..end)?.trim_end_matches(['\r', '\n']);
        spans.push([
            u64::try_from(offset + start).ok()?,
            u64::try_from(offset + start + content.len()).ok()?,
        ]);
        lower = end;
    }
}

fn block_entry_start(yaml: &str, lower: usize, child_start: usize, indent: usize) -> Option<usize> {
    let mut cursor = child_start;
    loop {
        let line = yaml.get(..cursor)?.rfind('\n').map_or(0, |index| index + 1);
        let start = line + indent;
        if start >= lower && start <= child_start && yaml.as_bytes().get(start) == Some(&b'-') {
            return Some(start);
        }
        if line <= lower {
            return None;
        }
        cursor = line - 1;
    }
}
