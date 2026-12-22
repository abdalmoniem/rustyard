use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::LazyLock;

const STYLE: &str = include_str!("../../../../../site/style.css");
// EXTERNAL: Other projects' READMEs link to this address, so it must not change.
pub(super) const BADGE: &str = "badge.svg";
const LISTED_BADGE: &[u8] = include_bytes!("../../../../../site/badge.svg");

// EXTERNAL: Google Search Console drops its verification of the site when this file is gone.
pub(super) const GOOGLE_VERIFICATION: (&str, &[u8]) = (
    "google639c88a330f36e38.html",
    b"google-site-verification: google639c88a330f36e38.html",
);

const INSTALL_PS1: &[u8] = include_bytes!("../../../../../site/install.ps1");
const INSTALL_SH: &[u8] = include_bytes!("../../../../../site/install.sh");

macro_rules! PIXEL_ICON {
    ($name:literal) => {
        (
            concat!("art/icon-", $name, ".svg"),
            include_bytes!(concat!("../../../../../docs/readme/icon-", $name, ".svg")),
        )
    };
}

macro_rules! CREW_BADGE {
    ($slug:literal) => {
        (
            concat!("crew/", $slug, ".svg"),
            include_bytes!(concat!("../../../../../site/crew/", $slug, ".svg")),
        )
    };
}

pub(super) const FILES: [(&str, &[u8]); 40] = [
    ("theme.js", include_bytes!("../../../../../site/theme.js")),
    ("install.ps1", INSTALL_PS1),
    ("install.sh", INSTALL_SH),
    (BADGE, LISTED_BADGE),
    (
        "fonts/Geist-Regular.woff2",
        include_bytes!("../../../../../site/fonts/Geist-Regular.woff2"),
    ),
    (
        "fonts/Geist-Medium.woff2",
        include_bytes!("../../../../../site/fonts/Geist-Medium.woff2"),
    ),
    (
        "fonts/Geist-SemiBold.woff2",
        include_bytes!("../../../../../site/fonts/Geist-SemiBold.woff2"),
    ),
    (
        "fonts/GeistMono-Regular.woff2",
        include_bytes!("../../../../../site/fonts/GeistMono-Regular.woff2"),
    ),
    (
        "fonts/GeistMono-Medium.woff2",
        include_bytes!("../../../../../site/fonts/GeistMono-Medium.woff2"),
    ),
    ("art/band.svg", include_bytes!("../../../../../site/art/band.svg")),
    ("art/footer.svg", include_bytes!("../../../../../site/art/footer.svg")),
    (
        "art/footer-night.svg",
        include_bytes!("../../../../../site/art/footer-night.svg"),
    ),
    (
        "art/wordmark.svg",
        include_bytes!("../../../../../site/art/wordmark.svg"),
    ),
    (
        "art/dissolve-orange.svg",
        include_bytes!("../../../../../site/art/dissolve-orange.svg"),
    ),
    ("art/rust-r.svg", include_bytes!("../../../../../site/art/rust-r.svg")),
    ("art/crown.svg", include_bytes!("../../../../../site/art/crown.svg")),
    (
        "art/dissolve-mask.svg",
        include_bytes!("../../../../../site/art/dissolve-mask.svg"),
    ),
    (
        "art/discord-arrow.svg",
        include_bytes!("../../../../../site/art/discord-arrow.svg"),
    ),
    (
        "art/discord-note.svg",
        include_bytes!("../../../../../site/art/discord-note.svg"),
    ),
    ("art/hero.gif", include_bytes!("../../../../../docs/assets/hero.gif")),
    ("art/hero.avif", include_bytes!("../../../../../docs/assets/hero.avif")),
    ("art/hero.png", include_bytes!("../../../../../docs/assets/hero.png")),
    PIXEL_ICON!("agents"),
    PIXEL_ICON!("bubble"),
    PIXEL_ICON!("compare"),
    PIXEL_ICON!("distro"),
    PIXEL_ICON!("list"),
    PIXEL_ICON!("native"),
    PIXEL_ICON!("oxidize"),
    PIXEL_ICON!("plus"),
    PIXEL_ICON!("private"),
    PIXEL_ICON!("puzzle"),
    PIXEL_ICON!("search"),
    PIXEL_ICON!("tools"),
    PIXEL_ICON!("verified"),
    CREW_BADGE!("deckhand"),
    CREW_BADGE!("rigger"),
    CREW_BADGE!("crane-operator"),
    CREW_BADGE!("foreman"),
    CREW_BADGE!("harbourmaster"),
];

pub(super) fn stylesheet() -> &'static str {
    static CSS: LazyLock<String> = LazyLock::new(|| {
        device_dark(&FILES.iter().fold(STYLE.to_string(), |css, (name, bytes)| {
            css.replace(&format!("\"/{name}\""), &format!("\"{}\"", versioned(name, bytes)))
        }))
    });
    &CSS
}

const PICKED_DARK: &str = r#":root[data-theme="dark"]"#;
const DEVICE_DARK: &str = r#":root:not([data-theme="light"])"#;

fn device_dark(css: &str) -> String {
    let mut copies = String::new();
    for (selectors, body) in top_level_rules(css) {
        let dark: Vec<String> = selectors
            .split(',')
            .map(str::trim)
            .filter(|s| s.contains(PICKED_DARK))
            .map(|s| s.replace(PICKED_DARK, DEVICE_DARK))
            .collect();
        if !dark.is_empty() {
            let _ = writeln!(copies, "  {} {{{body}}}", dark.join(", "));
        }
    }
    format!("{css}\n@media (prefers-color-scheme: dark) {{\n{copies}}}\n")
}

fn top_level_rules(css: &str) -> Vec<(&str, &str)> {
    let bytes = css.as_bytes();
    let (mut rules, mut depth, mut start, mut open, mut i) = (Vec::new(), 0, 0, 0, 0);
    let skip_to = |from: usize, end: &str| css[from..].find(end).map_or(css.len(), |e| from + e + end.len());
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = skip_to(i + 2, "*/");
                if depth == 0 {
                    start = i;
                }
                continue;
            }
            q @ (b'"' | b'\'') => {
                i = skip_to(i + 1, if q == b'"' { "\"" } else { "'" });
                continue;
            }
            b'{' => {
                if depth == 0 {
                    open = i;
                }
                depth += 1;
            }
            b'}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    rules.push((css[start..open].trim(), &css[open + 1..i]));
                    start = i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    rules
}

// EXTERNAL: Cloudflare tells browsers to keep these files for four hours, so a changed file needs a new address.
pub(super) fn asset(name: &str) -> String {
    static ADDRESSES: LazyLock<BTreeMap<&str, String>> = LazyLock::new(|| {
        FILES
            .into_iter()
            .chain([("style.css", stylesheet().as_bytes())])
            .map(|(name, bytes)| (name, versioned(name, bytes)))
            .collect()
    });
    match ADDRESSES.get(name) {
        Some(address) => address.clone(),
        None => panic!("no asset named {name}"),
    }
}

pub(super) fn versioned(name: &str, bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    let version: String = hash[..5].iter().map(|b| format!("{b:02x}")).collect();
    format!("/{name}?v={version}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::not_found;
    use crate::generate::pages;
    use crate::home::home;
    use crate::people::Faces;
    use crate::requests::Requests;
    use rustyard_core::registry::{Index, bundled};

    #[test]
    fn stylesheets_are_addressed_by_their_contents() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let style = asset("style.css");
        assert!(style.starts_with("/style.css?v=") && style.len() == "/style.css?v=".len() + 10);
        let home = home(&index, &Requests::default());
        assert!(home.contains(&format!("\"{style}\"")));
        assert!(!home.contains("\"/style.css\""), "style.css without a version");
        assert!(not_found().contains(&style));
    }

    #[test]
    fn a_dark_device_gets_the_dark_rules_until_the_visitor_picks_light() {
        let css = "/* a { } */ a { color: red; }\n:root[data-theme=\"dark\"] { --x: 1; }\n.b, :root[data-theme=\"dark\"] .c { d: \"}\"; }\n@media (x) { :root[data-theme=\"dark\"] .e { f: g; } }\n";
        let out = device_dark(css);
        let (kept, added) = out.split_at(css.len());
        assert_eq!(kept, css);
        assert_eq!(
            added,
            "\n@media (prefers-color-scheme: dark) {\n  :root:not([data-theme=\"light\"]) { --x: 1; }\n  :root:not([data-theme=\"light\"]) .c { d: \"}\"; }\n}\n"
        );
        let site = stylesheet();
        let picked = site.matches(PICKED_DARK).count();
        assert!(picked > 0, "the stylesheet has dark rules");
        assert_eq!(
            site.matches(DEVICE_DARK).count(),
            picked,
            "each dark rule once for the device"
        );
        assert!(site.contains(&format!(
            r#"{DEVICE_DARK} .yard {{ background-image: url("{}"); }}"#,
            asset("art/footer-night.svg")
        )));
    }

    #[test]
    fn a_picked_theme_is_set_before_the_page_is_drawn() {
        let (_, script) = FILES.iter().find(|(n, _)| *n == "theme.js").unwrap();
        let script = std::str::from_utf8(script).unwrap();
        let theme = include_str!("../../../../site-web/src/theme.rs");
        let key = theme
            .split("const KEY: &str = \"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        assert!(script.contains(&format!("getItem(\"{key}\")")), "the key {key}");
        let index = Index::parse(bundled().as_bytes()).unwrap();
        for (path, html) in pages(&index, &Faces::default(), &Requests::default())
            .iter()
            .chain([&("404.html".to_string(), not_found())])
        {
            let set = html.find(&format!(r#"<script src="{}"></script>"#, asset("theme.js")));
            let style = html.find(r#"<link rel="stylesheet""#).unwrap();
            assert!(set.is_some_and(|set| set < style), "{path}");
        }
    }

    #[test]
    fn the_install_script_checks_the_setup_and_leaves_the_installing_to_it() {
        let (_, script) = FILES.iter().find(|(n, _)| *n == "install.ps1").unwrap();
        let script = std::str::from_utf8(script).unwrap().to_lowercase();
        let code: Vec<&str> = script.lines().filter(|l| !l.trim_start().starts_with('#')).collect();
        let code = code.join("\n");
        for gone in ["invoke-restmethod", "expand-archive", "api.github.com"] {
            assert!(!code.contains(gone), "{gone} in {code}");
        }
        for part in [
            "releases/latest/download/rustyard-",
            "-pc-windows-msvc-setup.exe",
            ".sha256",
            "get-filehash",
            "--silent",
        ] {
            assert!(code.contains(part), "no {part} in {code}");
        }
        assert!(
            code.find("get-filehash") < code.find("--silent"),
            "the check comes first: {code}"
        );
    }

    #[test]
    fn the_listed_badge_matches_the_size_pages_give_it() {
        let svg = std::str::from_utf8(LISTED_BADGE).unwrap();
        assert!(svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" width="116" height="20""#));
        assert!(svg.contains("<title>Listed on Rustyard</title>"));
    }

    #[test]
    fn every_crew_level_has_its_badge() {
        for level in rustyard_core::crew::LEVELS {
            let file = format!("crew/{}.svg", level.slug);
            let (_, svg) = FILES.iter().find(|(name, _)| *name == file).expect(&file);
            let svg = std::str::from_utf8(svg).unwrap();
            assert!(
                svg.contains(&format!(r#"aria-label="Rustyard crew: {}""#, level.name)),
                "{file}"
            );
        }
    }
}
