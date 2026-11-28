//! Kairo core daemon.
//!
//! Phase 0 skeleton. Indexing, search, policy and egress modules arrive in
//! Phase 1 (see README §22). Design rules: README §7 and docs/adr/.

/// Version string reported by `kairo-core --version`.
fn version() -> String {
    format!("kairo-core {}", env!("CARGO_PKG_VERSION"))
}

fn main() {
    println!("{}", version());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_starts_with_name() {
        assert!(version().starts_with("kairo-core "));
    }
}
