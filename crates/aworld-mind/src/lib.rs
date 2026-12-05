//! A-MIND: reasoning.
//!
//! Responsibility (ARCHITECTURE §2/§8): the `LlmProvider` trait, provider implementations,
//! prompt assembly and parsing model output into actions. It stores no state and knows
//! nothing about transport.

pub mod persona;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_matches() {
        assert_eq!(env!("CARGO_PKG_NAME"), "aworld-mind");
    }
}
