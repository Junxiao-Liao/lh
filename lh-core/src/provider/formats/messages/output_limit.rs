use crate::provider::{ProviderError, ProviderErrorKind};

const SMALLEST_GUESS: u64 = 8192;
const SMALLEST_NAMED_LIMIT: u64 = 1024;

pub(crate) fn lower_output_limit(error: &ProviderError, asked: u64) -> Option<u64> {
    if !error.message.contains("max_tokens") {
        return None;
    }
    let named = match error.kind {
        ProviderErrorKind::InvalidRequest => error
            .message
            .split(|character: char| !character.is_ascii_digit())
            .filter_map(|digits| digits.parse().ok())
            .filter(|number| (SMALLEST_NAMED_LIMIT..asked).contains(number))
            .max(),
        ProviderErrorKind::ContextLengthExceeded => None,
        _ => return None,
    };
    named.or_else(|| (asked > SMALLEST_GUESS).then(|| (asked / 2).max(SMALLEST_GUESS)))
}
