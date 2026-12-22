use crate::layout::layout;
use crate::text::{esc, listed};
use rustyard_core::credits::PEOPLE;

pub(super) fn privacy_page() -> String {
    let people: Vec<String> = PEOPLE
        .iter()
        .map(|p| {
            format!(
                r#"<a href="{}">{}</a>"#,
                esc(p.linkedin.unwrap_or(p.github)),
                esc(p.name)
            )
        })
        .collect();
    let body = format!(
        r#"<header class="page-head"><h1>Privacy</h1>
<p class="intro">What rustyard.store saves, for how long, and how to stop it.</p></header>
<div class="doc">
<h2>When you only look around</h2>
<p>There are no accounts, cookies or ads. Search runs in your browser. If you pick the light or dark theme, your browser remembers it. The site is on GitHub Pages, behind Cloudflare. Like any website, they see your IP address when they send you a page.</p>
<h2>When a search finds nothing</h2>
<p>We count it, so we know which apps are missing. We save the day, the words you searched for, whether we found nothing or only something close, and how many times it happened.</p>
<ul>
<li>We do not save who searched: no IP address, no ID, no time of day, no country and no browser.</li>
<li>We do not count a search that is long, or that has an @, a slash or a long number in it.</li>
<li>Words that were searched fewer than 3 times are deleted after 30 days. The rest are deleted after 12 months.</li>
<li>We never show these words in public.</li>
</ul>
<p><strong>To turn it off,</strong> turn on <a href="https://globalprivacycontrol.org/">Global Privacy Control</a> in your browser. Then nothing is sent.</p>
<h2>When you vote or ask for an app</h2>
<p>You need no account. To count one vote for each person, we use two things:</p>
<ul>
<li><strong>A random ID.</strong> Your browser makes it the first time you vote or ask for an app, and keeps it together with a list of what you voted for. We save a scrambled form of the ID with your vote. It is different for each app, so we cannot see which votes came from the same browser. We keep it as long as we keep the vote.</li>
<li><strong>Your IP address.</strong> We save a scrambled form of it to stop one network from voting too many times. It is different each day, and we delete it after two days.</li>
</ul>
<p>We never save the ID or the address as they are. If you ask for an app, we save the name you write. We show it on the site if we approve it.</p>
<h2>How to delete it</h2>
<p>Press ✓ to remove a vote. That deletes the scrambled ID saved with it. To delete the ID in your browser, delete the data your browser keeps for rustyard.store. Votes you did not remove first stay in the count, and you can no longer remove them.</p>
<h2>The app, the command line and the API</h2>
<p>None of this is in the Rustyard app, the command line, the API or the MCP servers. They do not send or save your searches. <a href="/code-signing/">What the app sends over the network</a>.</p>
<h2>Who is responsible</h2>
<p>{people} run rustyard.store and are responsible for what it saves. Write to any of us if you have a question or want something deleted.</p>
</div>
"#,
        people = listed(&people),
    );
    layout(
        "Privacy · Rustyard",
        "What rustyard.store saves when a search finds nothing and when you vote, for how long, and how to stop it.",
        "privacy/",
        &body,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rustyard::PRIVACY;
    use crate::test_support::{main_of, without_tags};

    #[test]
    fn says_nothing_the_worker_does_not_do() {
        let page = privacy_page();
        let text = without_tags(main_of(&page)).to_lowercase();
        for text in [text.as_str(), PRIVACY] {
            assert!(!text.contains("anonym"), "a vote is tied to an ID");
            assert!(!text.contains("no tracking") && !text.contains("cookies or tracking"));
        }
        let store = include_str!("../../../../../votes-worker/src/store.rs");
        for (words, rule) in [
            ("deleted after 12 months", "'-12 months'"),
            ("deleted after 30 days", "'-30 days'"),
            ("fewer than 3 times", "SUM(n) < 3"),
            ("delete it after two days", "'-1 day'"),
        ] {
            assert!(text.contains(words), "{words}");
            assert!(store.contains(rule), "{rule}");
        }
        assert!(PRIVACY.contains(r#"<a href="/privacy/">How it works</a>"#));
    }
}
