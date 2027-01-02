use std::{cmp::Reverse, collections::BTreeMap};

const MAX_BYTES: usize = 1024 * 1024;
const STACK_NOT_KNOWN: &str = "no stack";
const REMAINING_STACKS: &str = "other";

pub(super) struct SampledStack {
    pub(super) thread: String,
    pub(super) functions_from_outer_to_inner: Vec<String>,
    pub(super) samples: u64,
}

pub(super) struct FoldedStacks {
    pub(super) text: String,
    pub(super) samples: u64,
}

pub(super) fn fold(stacks: Vec<SampledStack>) -> FoldedStacks {
    let mut samples_of_each: BTreeMap<String, u64> = BTreeMap::new();
    for stack in stacks {
        let samples = stack.samples;
        *samples_of_each.entry(stack_line(stack)).or_default() += samples;
    }
    let samples = samples_of_each.values().sum();
    let mut by_samples: Vec<(String, u64)> = samples_of_each.into_iter().collect();
    by_samples.sort_by_key(|(_, samples)| Reverse(*samples));
    let mut text = String::new();
    let mut remaining = 0;
    for (stack, samples) in by_samples {
        let line = format!("{stack} {samples}\n");
        if text.len() + line.len() <= MAX_BYTES {
            text.push_str(&line);
        } else {
            remaining += samples;
        }
    }
    if remaining > 0 {
        text.push_str(&format!("{REMAINING_STACKS} {remaining}\n"));
    }
    FoldedStacks { text, samples }
}

fn stack_line(stack: SampledStack) -> String {
    let functions = stack.functions_from_outer_to_inner;
    let not_known = functions.is_empty().then(|| STACK_NOT_KNOWN.to_owned());
    std::iter::once(stack.thread)
        .chain(functions)
        .chain(not_known)
        .map(|name| name.replace(';', ",").replace(['\n', '\r'], " "))
        .collect::<Vec<_>>()
        .join(";")
}
