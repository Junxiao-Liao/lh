use crate::terminal::Key;

pub const APPROVAL_GRACE_MS: u64 = 300;

pub fn approval_grace_deadline_ms(opened_at_ms: u64) -> u64 {
    opened_at_ms.saturating_add(APPROVAL_GRACE_MS)
}

pub fn is_approval_in_grace(opened_at_ms: u64, now_ms: u64) -> bool {
    now_ms < approval_grace_deadline_ms(opened_at_ms)
}

pub fn is_approval_commit_key(key: &Key) -> bool {
    matches!(
        key,
        Key::Enter
            | Key::Char(' ')
            | Key::Char('y')
            | Key::Char('Y')
            | Key::Char('n')
            | Key::Char('N')
            | Key::Char('1'..='9')
    )
}
