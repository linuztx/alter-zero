//! Check Meta's real device authorization response without approving a login.
//! See `docs/providers/meta.md`. Run with `cargo test --test live_meta -- --ignored`.

use alter_zero::llm::meta;

#[test]
#[ignore = "requests an unapproved device code from auth.meta.com"]
fn muse_issues_a_device_code_and_a_secure_approval_link() {
    let code = meta::request_device_code().expect("Meta Muse device authorization");
    // Keep both codes and the prefilled link out of the test output.
    assert!(!code.user_code().trim().is_empty());
    assert!(code.verification_link().starts_with("https://"));
}
