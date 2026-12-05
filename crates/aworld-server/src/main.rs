//! A-WORLD server.
//!
//! Responsibility (ARCHITECTURE §1/§2): hosts the shared realm, the WebSocket gateway and the
//! A-LINK relay. It never runs an LLM and never stores private agent memories (ROADMAP D1).
//! Implementation starts in MVP-20.

fn main() {
    println!("{}", banner());
}

fn banner() -> String {
    format!(
        "aworld-server {}: not implemented yet (MVP-20)",
        env!("CARGO_PKG_VERSION")
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn banner_names_the_server() {
        assert!(super::banner().starts_with("aworld-server "));
    }
}
