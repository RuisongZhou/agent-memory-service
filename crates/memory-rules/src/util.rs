/// Stable lowercase BLAKE3 digest for stored content and index keys.
pub fn hex_hash(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn persisted_digest_format() {
        assert_eq!(
            super::hex_hash("abc"),
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        );
    }
}
