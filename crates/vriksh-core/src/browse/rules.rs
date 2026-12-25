//! Which sites are near, and which buttons cannot be taken back.

/// The site of an address: its host, and its port if that is not the usual one. `None` for what is not a web page.
pub fn site(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let usual = match scheme.to_ascii_lowercase().as_str() {
        "http" => ":80",
        "https" => ":443",
        _ => return None,
    };
    let host = rest.split(['/', '?', '#', '\\']).next()?;
    // What stands before an "@" only looks like the site.
    let host = host.rsplit('@').next()?.to_ascii_lowercase();
    let host = host.strip_suffix(usual).unwrap_or(&host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then(|| host.to_owned())
}

/// Whether a site is on this PC or in the home network.
pub(super) fn is_near(site: &str) -> bool {
    let host = if site.starts_with('[') {
        site.split(']')
            .next()
            .unwrap_or_default()
            .trim_start_matches('[')
    } else {
        site.split(':').next().unwrap_or_default()
    };
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        return ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified();
    }
    if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
        return ip.is_loopback()
            || ip.is_unspecified()
            || (ip.segments()[0] & 0xfe00) == 0xfc00
            || (ip.segments()[0] & 0xffc0) == 0xfe80;
    }
    host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || !host.contains('.')
}

/// Words on a button after which something is bought, sent, published, deleted or agreed to.
const SERIOUS: [&str; 60] = [
    "buy",
    "pay",
    "order",
    "purchase",
    "checkout",
    "check out",
    "subscribe",
    "donate",
    "transfer",
    "withdraw",
    "deposit",
    "bid",
    "book",
    "reserve",
    "send",
    "submit",
    "post",
    "publish",
    "tweet",
    "reply",
    "comment",
    "share",
    "invite",
    "apply",
    "upload",
    "message",
    "delete",
    "remove",
    "erase",
    "unsubscribe",
    "close account",
    "deactivate",
    "reset",
    "sign in",
    "signin",
    "log in",
    "login",
    "sign up",
    "signup",
    "sign out",
    "log out",
    "logout",
    "register",
    "create account",
    "continue with",
    "confirm",
    "accept",
    "agree",
    "authorize",
    "authorise",
    "allow",
    "approve",
    "grant",
    "install",
    "merge",
    "deploy",
    // The most common ones elsewhere.
    "kaufen",
    "acheter",
    "comprar",
    "enviar",
];

/// Why the user should decide about a button themselves. This goes by its words alone, so it can miss one.
pub(super) fn serious(name: &str) -> bool {
    let small = name.to_lowercase();
    let word = |c: char| c.is_alphanumeric();
    // Words that cannot be judged here count as serious.
    small.chars().any(|c| c.is_alphabetic() && !c.is_ascii())
        || SERIOUS.iter().any(|serious| {
            small.match_indices(serious).any(|(at, _)| {
                let (before, after) = (
                    small[..at].chars().next_back(),
                    small[at + serious.len()..].chars().next(),
                );
                !before.is_some_and(word) && !after.is_some_and(word)
            })
        })
}

/// Whether a link says no more than that one can sign in where it leads.
pub(super) fn only_opens_sign_in(name: &str) -> bool {
    let mut rest = name.to_lowercase();
    let ways = ["sign in", "signin", "log in", "login", "sign up", "signup"];
    let found = ways.iter().any(|way| rest.contains(way));
    for way in ways {
        rest = rest.replace(way, " ");
    }
    found && !serious(&rest)
}
