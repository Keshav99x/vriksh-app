//! What looks like a password or a key is hidden, and normal work stays readable. All values are made up.

use vriksh_core::everywhere::is_private;
use vriksh_core::secrets::{hide, hide_typed, HIDDEN};

/// In pieces, so that nothing takes these for real ones.
const HEX: &str = concat!("9f8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c", "9f8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c");
const MIXED: &str = concat!("q7RkT2vWz9LmXp4B", "sJ8dHf3GcN6yAe5U_t1K");

#[test]
fn values_behind_the_name_of_a_secret_are_hidden() {
    for (text, value) in [
        ("SHOP_COOKIE_SECRET=swordfish", "swordfish"),
        ("DB_PASSWORD=\"correct horse\"", "correct horse"),
        ("$env:API_KEY = 'abc-def'", "abc-def"),
        ("{\"password\": \"hunter2\", \"user\": \"kim\"}", "hunter2"),
        ("{\\\"token\\\": \\\"abcdef\\\"}", "abcdef"),
        ("curl -H \"Authorization: Bearer abc.def.ghi1\" x", "abc.def.ghi1"),
        ("tool --password swordfish --user kim", "swordfish"),
        ("The password is hunter2.", "hunter2"),
        ("password: hunter2", "hunter2"),
        (&format!("add KEY {MIXED}"), MIXED),
        (&format!("hosting env add X {HEX}"), HEX),
        (concat!("use sk", "-abcdefghijk1mnopqrstuvwxyz now"), "abcdefghijk1mnop"),
    ] {
        let said = hide(text);
        assert!(!said.contains(value) && said.contains(HIDDEN), "{text} -> {said}");
        assert_eq!(hide(&said), said, "it stays as it is when it is read again");
    }
    let key = format!("a\n-----BEGIN RSA {}-----\nabc\ndef\n-----END RSA\nb", "PRIVATE KEY");
    let said = hide(&key);
    assert!(said.starts_with("a\n") && !said.contains("abc") && said.ends_with("b"), "{said}");
    assert_eq!(hide("A=1 PASSWORD=swordfish B=2"), "A=1 PASSWORD=[hidden: 9 characters] B=2");
}

#[test]
fn normal_work_stays_readable() {
    for text in [
        "git show 0123456789abcdef0123456789abcdef01234567",
        "commit 0123456789abcdef0123456789abcdef01234567",
        "sha256sum a.exe\n9f8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c9f8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c  a.exe",
        "\"integrity\": \"sha512-q7RkT2vWz9LmXp4BsJ8dHf3GcN6yAe5Ut1Kq7RkT2vWz9LmXp4B==\"",
        "C:\\Garden shop\\Seed-List-Series-2026-Balcony-Paper-2025.pdf",
        "id 123e4567-e89b-12d3-a456-426614174000",
        "https://example.com/file/d/1q7RkT2vWz9LmXp4BsJ8dHf3GcN6/view",
        "const token = sign(claims, secret);",
        "secret: process.env.SHOP_COOKIE_SECRET",
        "password = form.password",
        "function sign(claims: Claims, secret: string) {",
        "max_tokens: 4096, tokens: 200",
        "The existing GitHub CLI token is invalid.",
        "SHOP_COOKIE_SECRET is set in Hosting",
        "API_KEY=your-key-here",
        "echo $SECRET --token $TOKEN",
        "if (!secret || secret.length < 32) return",
        "MyVeryLongClassNameForTesting2026Version3Final",
    ] {
        assert_eq!(hide(text), text);
    }
}

#[test]
fn what_is_typed_into_a_page_is_looked_at_more_closely() {
    let short = "{\"ref\": \"e12\", \"text\": \"a8f3k29dk3m1q0z7\"}";
    assert_eq!(hide(short), short);
    let said = hide_typed(short);
    assert!(said.contains(HIDDEN) && said.contains("e12"), "{said}");
    let name = "{\"ref\": \"e12\", \"text\": \"Rainy Days Reading Club Meet Early 2026\"}";
    assert_eq!(hide_typed(name), name);
}

#[test]
fn a_sentence_about_a_key_is_no_key() {
    for good in [
        "The existing GitHub CLI token is invalid, so sign in again first",
        "SHOP_COOKIE_SECRET is set in Hosting for Production",
        "SECRET is read by api/test.js",
        "Token: the page asks for a new one after 7 days",
        "The token is 24 hours old at most",
        "PIN codes are not used",
    ] {
        assert!(!is_private(good), "{good}");
    }
    for bad in ["The secret is aB3xY9", "Password: swordfish", "PIN: 1234", "SECRET=1", &format!("Key {MIXED}"), &format!("Key {HEX}")] {
        assert!(is_private(bad), "{bad}");
    }
}
