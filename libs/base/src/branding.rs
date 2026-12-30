//! Display-only branding. Never use this name to construct a path, URI or service ID.
pub fn display_name(app_name: &str) -> &str {
    match app_name {
        "RustDesk" => "RustDesk Nexus",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::display_name;

    #[test]
    fn only_brand_the_default_client() {
        assert_eq!(display_name("RustDesk"), "RustDesk Nexus");
        assert_eq!(display_name("RustDesk Nexus"), "RustDesk Nexus");
        assert_eq!(display_name("RustDesk-Admin"), "RustDesk-Admin");
        assert_eq!(display_name("Support"), "Support");
    }
}
