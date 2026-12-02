//! Compatibility for upstream fields that require a `&'static str`.
//!
//! Repeated values reuse one allocation. Distinct values necessarily live for
//! the process lifetime: callers of the static builder API may retain them.
//! Prefer borrowed render paths wherever the upstream API permits borrowing.
use std::{
    collections::HashSet,
    sync::{LazyLock, Mutex},
};

static TEXT: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub(crate) fn intern(value: &str) -> &'static str {
    if value.is_empty() {
        return "";
    }
    let mut text = TEXT.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(&existing) = text.get(value) {
        return existing;
    }
    let value: &'static str = Box::leak(value.to_owned().into_boxed_str());
    text.insert(value);
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_static_symbols_reuse_storage_across_threads() {
        let expected = intern("test symbol: ◈");
        let workers: Vec<_> = (0..8)
            .map(|_| std::thread::spawn(|| intern(&String::from("test symbol: ◈"))))
            .collect();
        for worker in workers {
            assert!(std::ptr::eq(expected, worker.join().unwrap()));
        }
        assert_eq!(intern(""), "");
        assert_ne!(intern("test symbol: ◇"), expected);
    }
}
