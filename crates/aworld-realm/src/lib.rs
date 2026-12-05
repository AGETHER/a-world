//! A-REALM types and rules.
//!
//! Responsibility (ARCHITECTURE §2/§5, ROADMAP D12): the `Action` and realm event types,
//! locations, presence, the realm clock and action validation. This crate is pure: no I/O,
//! no async runtime. The same rules run in the server and in the desktop offline sandbox.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_matches() {
        assert_eq!(env!("CARGO_PKG_NAME"), "aworld-realm");
    }
}
