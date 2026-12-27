//! PirateBay search: a proxy's HTML result table, else the JSON API behind thepiratebay.org (its own pages fill in their
//! results with JavaScript, so there is no table to read).

use crate::db::db;
use crate::models::{Quality, TorrentInfo};
use regex::Regex;
use scraper::{Html, Selector};
use serde::Deserialize;
use std::sync::OnceLock;
use std::time::Duration;

const API: &str = "https://apibay.org/q.php";
/// How long the proxy may take before the API is asked instead.
const PROXY_TIMEOUT: Duration = Duration::from_secs(8);
/// API results carry only a hash; these are the trackers thepiratebay.org adds to its magnets.
const TRACKERS: [&str; 6] = [
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://tracker.bittor.pw:1337/announce",
    "udp://public.popcorn-tracker.org:6969/announce",
    "udp://tracker.dler.org:6969/announce",
    "udp://open.demonii.com:1337/announce",
];

/// One API result (the numbers come as strings).
#[derive(Deserialize)]
struct ApiItem {
    name: String,
    info_hash: String,
    seeders: String,
    leechers: String,
    size: String,
}

pub(super) async fn search(base: &str, query: &str, forced: bool) -> Vec<TorrentInfo> {
    let url = format!("{}/search/{}/1/99/0", base.trim_end_matches('/'), urlencoding::encode(query));
    if !forced && let Some(cached) = db().cache_get::<Vec<TorrentInfo>>(&url).filter(|c| !c.is_empty()) {
        return cached;
    }
    let mut results = match tokio::time::timeout(PROXY_TIMEOUT, crate::http::get_text(&url)).await {
        Ok(Ok(html)) => parse(&html),
        _ => Vec::new(),
    };
    if results.is_empty() {
        let api = format!("{API}?q={}&cat=0", urlencoding::encode(query));
        results = crate::http::get_text(&api).await.map(|json| parse_api(&json)).unwrap_or_default();
    }
    if !results.is_empty() {
        db().cache_put(&url, &results, 3);
    }
    results
}

fn parse(html: &str) -> Vec<TorrentInfo> {
    let doc = Html::parse_document(html);
    let sel = |s: &str| Selector::parse(s).unwrap();
    let (rows, title_sel, title_alt, magnet_sel, desc_sel, size_alt, right_sel) = (
        sel("#searchResult tbody tr"),
        sel("a.detLink"),
        sel("td:nth-child(2) > a"),
        sel("a[href^='magnet']"),
        sel("font.detDesc"),
        sel("td:nth-child(5)"),
        sel("td[align='right']"),
    );
    let text = |e: scraper::ElementRef| e.text().collect::<String>().trim().to_string();
    doc.select(&rows)
        .filter_map(|row| {
            let title = row.select(&title_sel).next().or_else(|| row.select(&title_alt).next()).map(text)?;
            let magnet = row.select(&magnet_sel).next()?.value().attr("href")?.to_string();
            let size_text = row.select(&desc_sel).next().or_else(|| row.select(&size_alt).next()).map(text).unwrap_or_default();
            let right: Vec<String> = row.select(&right_sel).map(text).collect();
            let (seeds, leech) = if right.len() > 2 { (1, 2) } else { (0, 1) };
            Some(TorrentInfo {
                quality: Quality::parse(&title),
                title,
                url: magnet,
                size: parse_size(&size_text),
                seeders: right.get(seeds).cloned().unwrap_or_default(),
                leechers: right.get(leech).cloned().unwrap_or_default(),
                provider: "PirateBay".into(),
                ..Default::default()
            })
        })
        .collect()
}

fn parse_api(json: &str) -> Vec<TorrentInfo> {
    serde_json::from_str::<Vec<ApiItem>>(json)
        .unwrap_or_default()
        .into_iter()
        // "No results returned" comes as one item with an all-zero hash
        .filter(|i| i.info_hash.bytes().any(|b| b != b'0'))
        .map(|i| {
            let mut url = format!("magnet:?xt=urn:btih:{}&dn={}", i.info_hash, urlencoding::encode(&i.name));
            for tracker in TRACKERS {
                url.push_str("&tr=");
                url.push_str(&urlencoding::encode(tracker));
            }
            TorrentInfo {
                quality: Quality::parse(&i.name),
                url,
                size: i.size.parse().map(super::local::crate_size).unwrap_or_default(),
                seeders: i.seeders,
                leechers: i.leechers,
                provider: "PirateBay".into(),
                title: i.name,
                ..Default::default()
            }
        })
        .collect()
}

fn parse_size(text: &str) -> String {
    static SIZE: OnceLock<Regex> = OnceLock::new();
    let re = SIZE.get_or_init(|| Regex::new(r"(?i)(\d+(?:\.\d+)?)\s?(GiB|MiB|KiB)").unwrap());
    re.captures(text).map(|c| format!("{} {}", &c[1], c[2].replace("i", ""))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn api_results() {
        let json = r#"[{"id":"1","name":"Some Movie 1080p","info_hash":"2C6B6858D61DA9543D4231A71DB4B1C9264B0685","leechers":"11","seeders":"34","size":"3654957056"}]"#;
        let found = super::parse_api(json);
        assert_eq!(found.len(), 1);
        assert!(found[0].url.starts_with("magnet:?xt=urn:btih:2C6B6858D61DA9543D4231A71DB4B1C9264B0685&dn=Some%20Movie%201080p&tr=udp%3A"));
        assert_eq!((found[0].seeders.as_str(), found[0].leechers.as_str()), ("34", "11"));
        assert!(found[0].size.ends_with("GB"), "{}", found[0].size);
    }

    #[test]
    fn api_no_results() {
        let json = r#"[{"id":"0","name":"No results returned","info_hash":"0000000000000000000000000000000000000000","leechers":"0","seeders":"0","size":"0"}]"#;
        assert!(super::parse_api(json).is_empty());
        assert!(super::parse_api("<html>").is_empty());
    }
}
