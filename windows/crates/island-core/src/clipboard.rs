//! Bounded, memory-only clipboard history. No I/O: nothing here ever reaches a disk.
pub const MAX_ENTRIES: usize = 12;
pub const MAX_CHARS: usize = 4000;
pub const LIFETIME_MS: u64 = 30 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    pub text: String,
    pub at_ms: u64,
}
impl Item {
    /// One display line: control characters and runs of spaces collapsed.
    pub fn preview(&self) -> String {
        self.text
            .split(|c: char| c.is_whitespace() || c.is_control())
            .filter(|w| !w.is_empty())
            .flat_map(|w| [w, " "])
            .collect::<String>()
            .trim_end()
            .chars()
            .take(64)
            .collect()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    TooLong,
    Sensitive,
}
#[derive(Default)]
pub struct History {
    items: Vec<Item>,
    next: u32,
}
impl History {
    /// Newest first. Copying an existing text moves it back to the top.
    pub fn add(&mut self, text: String, now_ms: u64) -> Result<(), Refusal> {
        if text.trim().is_empty() {
            return Err(Refusal::Empty);
        }
        if text.chars().count() > MAX_CHARS {
            return Err(Refusal::TooLong);
        }
        if looks_sensitive(&text) {
            return Err(Refusal::Sensitive);
        }
        self.prune(now_ms);
        self.items.retain(|item| item.text != text);
        self.next = self.next.wrapping_add(1);
        self.items.insert(
            0,
            Item {
                id: self.next,
                text,
                at_ms: now_ms,
            },
        );
        self.items.truncate(MAX_ENTRIES);
        Ok(())
    }
    pub fn items(&self) -> &[Item] {
        &self.items
    }
    pub fn get(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }
    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        self.items.len() != before
    }
    pub fn clear(&mut self) {
        self.items.clear();
    }
    pub fn prune(&mut self, now_ms: u64) -> bool {
        let before = self.items.len();
        self.items
            .retain(|item| now_ms.saturating_sub(item.at_ms) < LIFETIME_MS);
        self.items.len() != before
    }
    /// The single instant at which the next item has to be erased.
    pub fn next_expiry(&self) -> Option<u64> {
        self.items
            .iter()
            .map(|item| item.at_ms.saturating_add(LIFETIME_MS))
            .min()
    }
}

/// Best effort only: recognizes common secret shapes. It cannot recognize every password,
/// which is why the history is off by default, never written to disk and short lived.
pub fn looks_sensitive(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("private key-----")
        || [
            "password=",
            "password:",
            "passwd=",
            "mot de passe:",
            "mot de passe :",
            "api_key=",
            "apikey=",
            "api-key:",
            "secret=",
            "client_secret",
            "access_token",
            "authorization: bearer",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
    {
        return true;
    }
    let token = |word: &str| {
        let word = word.trim_matches(|c: char| "\"'`,;()<>[]{}".contains(c));
        let prefixed = [
            "sk-",
            "sk_live_",
            "rk_live_",
            "ghp_",
            "gho_",
            "ghs_",
            "github_pat_",
            "glpat-",
            "xoxb-",
            "xoxp-",
            "AIza",
            "AKIA",
            "ASIA",
        ]
        .iter()
        .any(|p| word.starts_with(p) && word.len() >= p.len() + 12);
        let jwt = word.starts_with("eyJ") && word.matches('.').count() == 2 && word.len() > 40;
        prefixed || jwt
    };
    if text.split_whitespace().any(token) {
        return true;
    }
    card_number(text) || password_shaped(text.trim())
}
/// 13 to 19 digits, spaces or dashes only, with a valid Luhn sum.
fn card_number(text: &str) -> bool {
    let text = text.trim();
    if !text
        .chars()
        .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
    {
        return false;
    }
    let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(10)).collect();
    (13..=19).contains(&digits.len())
        && digits
            .iter()
            .rev()
            .enumerate()
            .map(|(i, &d)| match (i % 2, d * 2) {
                (0, _) => d,
                (_, double) if double > 9 => double - 9,
                (_, double) => double,
            })
            .sum::<u32>()
            % 10
            == 0
}
/// A lone word mixing the four character classes, excluding addresses and paths.
fn password_shaped(text: &str) -> bool {
    (8..=64).contains(&text.chars().count())
        && !text.chars().any(char::is_whitespace)
        && !text.contains(['/', '\\'])
        && text.chars().any(char::is_lowercase)
        && text.chars().any(char::is_uppercase)
        && text.chars().any(|c| c.is_ascii_digit())
        && text.chars().any(|c| "!#$%^&*+=?@|~".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_bounded_deduplicated_and_expires() {
        let mut h = History::default();
        assert_eq!(h.add("  \n".into(), 0), Err(Refusal::Empty));
        assert_eq!(h.add("a".repeat(MAX_CHARS + 1), 0), Err(Refusal::TooLong));
        for i in 0..20u64 {
            h.add(format!("note {i}"), i).unwrap();
        }
        assert_eq!(h.items().len(), MAX_ENTRIES);
        assert_eq!(h.items()[0].text, "note 19");
        h.add("note 10".into(), 100).unwrap();
        assert_eq!(h.items().len(), MAX_ENTRIES);
        assert_eq!(h.items()[0].text, "note 10");
        let id = h.items()[1].id;
        assert!(h.get(id).is_some() && h.remove(id) && !h.remove(id));
        assert_eq!(h.next_expiry(), Some(8 + LIFETIME_MS)); // "note 8" is the oldest
        assert!(!h.prune(100));
        assert!(h.prune(LIFETIME_MS + 50));
        assert_eq!(h.items().len(), 1);
        assert!(h.prune(u64::MAX));
        assert_eq!(h.next_expiry(), None);
        h.add("x".into(), 0).unwrap();
        h.clear();
        assert!(h.items().is_empty());
    }
    #[test]
    fn common_secret_shapes_are_refused_and_ordinary_text_is_kept() {
        for secret in [
            "-----BEGIN OPENSSH PRIVATE KEY-----\nabc",
            "DB_PASSWORD=hunter2",
            "ghp_0123456789abcdefghij",
            "clé : sk-proj-0123456789abcdef",
            "AKIAIOSFODNN7EXAMPLE",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.signaturepart",
            "4111 1111 1111 1111",
            "Tr0ub4dor&Zx!",
        ] {
            assert!(looks_sensitive(secret), "{secret}");
            assert_eq!(
                History::default().add(secret.into(), 0),
                Err(Refusal::Sensitive)
            );
        }
        for ordinary in [
            "Rendez-vous demain à 14h",
            "https://example.com/Page?id=42&x=Ab!",
            r"C:\Users\Moi\Documents\Rapport-2026.pdf",
            "1234 5678 9012 3456 7",
            "06 12 34 56 78",
            "sk-court",
            "CamelCase",
        ] {
            assert!(!looks_sensitive(ordinary), "{ordinary}");
        }
    }
    #[test]
    fn preview_is_one_bounded_line() {
        let item = Item {
            id: 1,
            text: format!("  a\r\n\tb   c {}", "d".repeat(200)),
            at_ms: 0,
        };
        assert!(item.preview().starts_with("a b c d"));
        assert_eq!(item.preview().chars().count(), 64);
    }
}
