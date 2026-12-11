use serde_json::Value;

pub struct ResultItem {
    pub id: String,
    pub url: String,
    pub title: String,
    pub snippet: String,
    pub site: String,
    pub domain: String,
    pub crumb: String,
    pub fav_char: String,
}

pub struct AiCard {
    pub answer: String,
    pub code: Option<String>,
}

pub struct Widget {
    pub title: String,
    pub sub: String,
    pub rows: Vec<(&'static str, String)>,
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn highlight(text: &str, q: &str) -> String {
    let mut out = esc(text);
    for w in q.split_whitespace().filter(|w| w.chars().count() > 1) {
        let w = esc(w);
        let lower = out.to_lowercase();
        if let Some(i) = lower.find(&w.to_lowercase()) {
            if out.is_char_boundary(i) && out.is_char_boundary(i + w.len()) {
                out.replace_range(i..i + w.len(), &format!("<b>{}</b>", &out[i..i + w.len()]));
            }
        }
    }
    out
}

pub fn check_bang(q: &str) -> Option<String> {
    let trimmed = q.trim();
    if !trimmed.starts_with('!') {
        return None;
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let bang = parts.next()?.to_lowercase();
    let rest = parts.next().unwrap_or("").trim();
    let enc = urlencoding::encode(rest);
    let url = match bang.as_str() {
        "!g" => format!("https://www.google.com/search?q={enc}"),
        "!yt" => format!("https://www.youtube.com/results?search_query={enc}"),
        "!gh" => format!("https://github.com/search?q={enc}"),
        "!w" => format!("https://en.wikipedia.org/wiki/Special:Search?search={enc}"),
        "!maps" => format!("https://www.google.com/maps/search/{enc}"),
        "!crates" => format!("https://crates.io/search?q={enc}"),
        "!npm" => format!("https://www.npmjs.com/search?q={enc}"),
        "!ddg" => format!("https://duckduckgo.com/?q={enc}"),
        _ => return None,
    };
    Some(url)
}

pub fn eval_math(q: &str) -> Option<String> {
    let s = q.trim();
    if s.is_empty()
        || !s.bytes().any(|b| matches!(b, b'+' | b'-' | b'*' | b'/'))
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'*' | b'/' | b'(' | b')' | b'.' | b' '))
    {
        return None;
    }
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut pos = 0usize;
    let val = parse_expr(&bytes, &mut pos)?;
    if pos != bytes.len() || !val.is_finite() {
        return None;
    }
    if (val - val.round()).abs() < 1e-9 {
        Some(format!("{}", val.round() as i64))
    } else {
        let formatted = format!("{val:.6}");
        Some(formatted.trim_end_matches('0').trim_end_matches('.').to_string())
    }
}

fn parse_expr(b: &[u8], p: &mut usize) -> Option<f64> {
    let mut v = parse_term(b, p)?;
    while *p < b.len() {
        match b[*p] {
            b'+' => {
                *p += 1;
                v += parse_term(b, p)?;
            }
            b'-' => {
                *p += 1;
                v -= parse_term(b, p)?;
            }
            _ => break,
        }
    }
    Some(v)
}

fn parse_term(b: &[u8], p: &mut usize) -> Option<f64> {
    let mut v = parse_factor(b, p)?;
    while *p < b.len() {
        match b[*p] {
            b'*' => {
                *p += 1;
                v *= parse_factor(b, p)?;
            }
            b'/' => {
                *p += 1;
                let d = parse_factor(b, p)?;
                if d.abs() < 1e-12 {
                    return None;
                }
                v /= d;
            }
            _ => break,
        }
    }
    Some(v)
}

fn parse_factor(b: &[u8], p: &mut usize) -> Option<f64> {
    if *p >= b.len() {
        return None;
    }
    if b[*p] == b'-' {
        *p += 1;
        return Some(-parse_factor(b, p)?);
    }
    if b[*p] == b'(' {
        *p += 1;
        let v = parse_expr(b, p)?;
        if *p >= b.len() || b[*p] != b')' {
            return None;
        }
        *p += 1;
        return Some(v);
    }
    let start = *p;
    let mut seen_dot = false;
    while *p < b.len() && (b[*p].is_ascii_digit() || (b[*p] == b'.' && !seen_dot)) {
        if b[*p] == b'.' {
            seen_dot = true;
        }
        *p += 1;
    }
    if *p == start {
        return None;
    }
    std::str::from_utf8(&b[start..*p]).ok()?.parse::<f64>().ok()
}

fn unescape_html(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    unescape_html(out.trim())
}

fn extract_domain_and_crumb(raw_url: &str) -> (String, String, String) {
    let clean = raw_url
        .strip_prefix("https://")
        .or_else(|| raw_url.strip_prefix("http://"))
        .unwrap_or(raw_url);
    let mut parts = clean.splitn(2, '/');
    let host = parts.next().unwrap_or("web").trim_start_matches("www.");
    let path = parts.next().unwrap_or("").trim_end_matches('/');
    let crumb = if path.is_empty() {
        format!("https://{host}")
    } else {
        let short_path: String = path.chars().take(36).collect();
        format!("https://{host} › {}", short_path.replace('/', " › "))
    };
    let fav = host
        .chars()
        .next()
        .unwrap_or('Z')
        .to_uppercase()
        .to_string();
    (host.to_string(), crumb, fav)
}

fn resolve_ddg_url(href: &str) -> String {
    let unescaped = unescape_html(href);
    if let Some(idx) = unescaped.find("uddg=") {
        let encoded = &unescaped[idx + 5..];
        let end = encoded.find('&').unwrap_or(encoded.len());
        if let Ok(decoded) = urlencoding::decode(&encoded[..end]) {
            return decoded.into_owned();
        }
    }
    if unescaped.starts_with("//") {
        format!("https:{unescaped}")
    } else {
        unescaped
    }
}

pub async fn fetch_ddg_html(http: &reqwest::Client, q: &str) -> Vec<ResultItem> {
    let url = format!("https://html.duckduckgo.com/html/?q={}", urlencoding::encode(q));
    let Ok(resp) = http.get(&url).timeout(std::time::Duration::from_secs(4)).send().await else {
        return Vec::new();
    };
    let Ok(html) = resp.text().await else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut cursor = 0usize;
    let marker = "class=\"result__a\"";

    while let Some(pos) = html[cursor..].find(marker) {
        let abs = cursor + pos;
        let tag_start = html[..abs].rfind('<').unwrap_or(abs);
        let tag_end = match html[abs..].find('>') {
            Some(e) => abs + e,
            None => break,
        };
        let tag = &html[tag_start..=tag_end];
        let href = if let Some(h) = tag.find("href=\"") {
            let s = &tag[h + 6..];
            s.find('"').map(|e| &s[..e]).unwrap_or("")
        } else {
            ""
        };

        let close_a = match html[tag_end..].find("</a>") {
            Some(e) => tag_end + e,
            None => break,
        };
        let title = strip_tags(&html[tag_end + 1..close_a]);
        let resolved_url = resolve_ddg_url(href);

        let snippet_window_end = (close_a + 1400).min(html.len());
        let window = &html[close_a..snippet_window_end];
        let snippet = if let Some(sp) = window.find("class=\"result__snippet\"") {
            if let Some(gt) = window[sp..].find('>') {
                let s_start = sp + gt + 1;
                let s_end = window[s_start..]
                    .find("</a>")
                    .or_else(|| window[s_start..].find("</div>"))
                    .unwrap_or(window.len() - s_start);
                strip_tags(&window[s_start..s_start + s_end])
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        cursor = close_a + 4;

        if title.is_empty()
            || !resolved_url.starts_with("http")
            || resolved_url.contains("duckduckgo.com/y.js")
        {
            continue;
        }

        let (domain, crumb, fav_char) = extract_domain_and_crumb(&resolved_url);
        let site = domain
            .split('.')
            .next()
            .unwrap_or("Web")
            .to_string();

        out.push(ResultItem {
            id: format!("live-{}", out.len() + 1),
            url: resolved_url,
            title,
            snippet: highlight(
                if snippet.is_empty() {
                    "Verified live result from Zinkyte Web Index."
                } else {
                    &snippet
                },
                q,
            ),
            site,
            domain,
            crumb,
            fav_char,
        });

        if out.len() >= 12 {
            break;
        }
    }

    out
}

pub async fn fetch_wiki(
    http: &reqwest::Client,
    q: &str,
) -> Option<(String, String, String, &'static str)> {
    let is_hi = q.chars().any(|c| ('\u{0900}'..='\u{097F}').contains(&c));
    let lang = if is_hi { "hi" } else { "en" };
    let search_url = format!(
        "https://{lang}.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&srlimit=1&format=json&utf8=1",
        urlencoding::encode(q)
    );
    let resp = http.get(&search_url).send().await.ok()?;
    let json: Value = resp.json().await.ok()?;
    let title = json["query"]["search"][0]["title"].as_str()?.to_string();

    let summary_url = format!(
        "https://{lang}.wikipedia.org/api/rest_v1/page/summary/{}",
        urlencoding::encode(&title.replace(' ', "_"))
    );
    let sresp = http.get(&summary_url).send().await.ok()?;
    let sjson: Value = sresp.json().await.ok()?;
    let extract = sjson["extract"].as_str()?.to_string();
    let page_url = sjson["content_urls"]["desktop"]["page"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!(
                "https://{lang}.wikipedia.org/wiki/{}",
                urlencoding::encode(&title.replace(' ', "_"))
            )
        });
    Some((
        title,
        extract,
        page_url,
        if is_hi { "Wikipedia (हिन्दी)" } else { "Wikipedia" },
    ))
}

pub async fn fetch_suggest(http: &reqwest::Client, q: &str) -> Vec<String> {
    let url = format!(
        "https://ac.duckduckgo.com/ac/?q={}&type=list",
        urlencoding::encode(q)
    );
    let Ok(resp) = http.get(&url).send().await else {
        return Vec::new();
    };
    let Ok(val) = resp.json::<Value>().await else {
        return Vec::new();
    };
    val.get(1)
        .and_then(|arr| arr.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .take(8)
                .collect()
        })
        .unwrap_or_default()
}

fn is_safe_public_url(raw: &str) -> bool {
    let lower = raw.to_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return false;
    }
    let after_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .unwrap_or("");
    let host_port = after_scheme.split('/').next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("");
    if host.is_empty()
        || host == "localhost"
        || host.starts_with("127.")
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || host.starts_with("169.254.")
        || host.starts_with("0.")
        || host.starts_with('[')
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return false;
    }
    true
}

fn find_ascii_ci(haystack: &str, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

fn remove_tag_blocks(mut html: String, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    loop {
        let Some(start) = find_ascii_ci(&html, open.as_bytes()) else {
            break;
        };
        let Some(end_rel) = find_ascii_ci(&html[start..], close.as_bytes()) else {
            html.truncate(start);
            break;
        };
        let end = start + end_rel + close.len();
        html.replace_range(start..end, " ");
    }
    html
}

pub async fn fetch_clean_url(
    http: &reqwest::Client,
    raw_url: &str,
) -> Option<(String, String, String)> {
    if !is_safe_public_url(raw_url) {
        return None;
    }
    let resp = http.get(raw_url).send().await.ok()?;
    let raw_html = resp.text().await.ok()?;
    let clipped: String = raw_html.chars().take(180_000).collect();

    let title = if let (Some(ts), Some(te)) = (
        find_ascii_ci(&clipped, b"<title"),
        find_ascii_ci(&clipped, b"</title>"),
    ) {
        if let Some(gt) = clipped[ts..].find('>') {
            let s = ts + gt + 1;
            if s < te {
                strip_tags(&clipped[s..te])
            } else {
                raw_url.to_string()
            }
        } else {
            raw_url.to_string()
        }
    } else {
        raw_url.to_string()
    };

    let mut cleaned = remove_tag_blocks(clipped, "script");
    cleaned = remove_tag_blocks(cleaned, "style");
    cleaned = remove_tag_blocks(cleaned, "svg");
    cleaned = remove_tag_blocks(cleaned, "noscript");
    cleaned = remove_tag_blocks(cleaned, "nav");
    cleaned = remove_tag_blocks(cleaned, "footer");

    let mut body = String::new();
    let mut cursor = 0usize;
    let mut chars_out = 0usize;

    while cursor < cleaned.len() && chars_out < 5000 {
        let slice = &cleaned[cursor..];
        let next_p = find_ascii_ci(slice, b"<p");
        let next_h = find_ascii_ci(slice, b"<h2");
        let next = match (next_p, next_h) {
            (Some(a), Some(b)) => Some((a.min(b), a <= b)),
            (Some(a), None) => Some((a, true)),
            (None, Some(b)) => Some((b, false)),
            (None, None) => None,
        };
        let Some((rel, is_p)) = next else {
            break;
        };
        let start = cursor + rel;
        let Some(gt) = cleaned[start..].find('>') else {
            break;
        };
        let content_start = start + gt + 1;
        let close_tag = if is_p { b"</p>".as_slice() } else { b"</h2>".as_slice() };
        let Some(end_rel) = find_ascii_ci(&cleaned[content_start..], close_tag) else {
            cursor = content_start;
            continue;
        };
        let text = strip_tags(&cleaned[content_start..content_start + end_rel]);
        cursor = content_start + end_rel + close_tag.len();
        if text.chars().count() < 25 {
            continue;
        }
        chars_out += text.chars().count();
        if is_p {
            body.push_str(&format!("<p>{}</p>", esc(&text)));
        } else {
            body.push_str(&format!("<h4>{}</h4>", esc(&text)));
        }
    }

    if body.is_empty() {
        body = format!(
            "<p>Reader preview could not extract structured paragraphs. <a href=\"{}\" target=\"_blank\" rel=\"noreferrer noopener\">Open original page →</a></p>",
            esc(raw_url)
        );
    }

    let (domain, _, _) = extract_domain_and_crumb(raw_url);
    Some((title, domain, body))
}


pub async fn fetch_wiki_list(http: &reqwest::Client, q: &str) -> Vec<ResultItem> {
    let is_hi = q.chars().any(|c| ('\u{0900}'..='\u{097F}').contains(&c));
    let lang = if is_hi { "hi" } else { "en" };
    let search_url = format!(
        "https://{lang}.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&srlimit=5&format=json&utf8=1",
        urlencoding::encode(q)
    );
    let Ok(resp) = http.get(&search_url).send().await else {
        return Vec::new();
    };
    let Ok(json) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Some(items) = json["query"]["search"].as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let title = item["title"].as_str()?.to_string();
            let raw_snip = item["snippet"].as_str().unwrap_or("");
            let clean_snip = strip_tags(raw_snip);
            let slug = urlencoding::encode(&title.replace(' ', "_")).into_owned();
            let page_url = format!("https://{lang}.wikipedia.org/wiki/{slug}");
            Some(ResultItem {
                id: format!("wiki-{}", idx + 1),
                url: page_url,
                title: format!("{title} — Wikipedia"),
                snippet: highlight(&clean_snip, q),
                site: if is_hi { "Wikipedia (हिन्दी)" } else { "Wikipedia" }.into(),
                domain: format!("{lang}.wikipedia.org"),
                crumb: format!("https://{lang}.wikipedia.org › wiki"),
                fav_char: "W".into(),
            })
        })
        .collect()
}

pub async fn fetch_hn_algolia(http: &reqwest::Client, q: &str) -> Vec<ResultItem> {
    let url = format!(
        "https://hn.algolia.com/api/v1/search?query={}&hitsPerPage=5",
        urlencoding::encode(q)
    );
    let Ok(resp) = http.get(&url).send().await else {
        return Vec::new();
    };
    let Ok(json) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Some(hits) = json["hits"].as_array() else {
        return Vec::new();
    };
    hits.iter()
        .enumerate()
        .filter_map(|(idx, h)| {
            let title = h["title"].as_str()?.to_string();
            let obj_id = h["objectID"].as_str().unwrap_or("");
            let target_url = h["url"]
                .as_str()
                .filter(|u| u.starts_with("http"))
                .map(str::to_string)
                .unwrap_or_else(|| format!("https://news.ycombinator.com/item?id={obj_id}"));
            let pts = h["points"].as_i64().unwrap_or(0);
            let comments = h["num_comments"].as_i64().unwrap_or(0);
            let (domain, crumb, fav_char) = extract_domain_and_crumb(&target_url);
            Some(ResultItem {
                id: format!("hn-{}", idx + 1),
                url: target_url,
                title,
                snippet: highlight(
                    &format!("Community discussion · {pts} points · {comments} comments on Hacker News."),
                    q,
                ),
                site: domain.split('.').next().unwrap_or("HN").to_string(),
                domain,
                crumb,
                fav_char,
            })
        })
        .collect()
}

pub fn api_base() -> String {
    std::env::var("ZINKYTE_API_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:8080".to_string())
}

pub async fn fetch_zinkyte_backend(
    http: &reqwest::Client,
    q: &str,
    lens: &str,
    page: u32,
) -> Option<(Vec<ResultItem>, Option<AiCard>, Option<Widget>, u64)> {
    let vertical = match lens {
        "news" => "news",
        "docs" => "code",
        _ => "web",
    };
    let url = format!(
        "{}/v1/search?q={}&summary=1&page={}&per_page=8&vertical={}",
        api_base(),
        urlencoding::encode(q),
        page.max(1),
        vertical
    );
    let Ok(resp) = http.get(&url).send().await else {
        return None;
    };
    if !resp.status().is_success() {
        return None;
    }
    let Ok(json) = resp.json::<Value>().await else {
        return None;
    };

    let total_hits = json["total_hits"].as_u64().unwrap_or(0);
    let mut items = Vec::new();
    if let Some(hits) = json["hits"].as_array() {
        for (idx, h) in hits.iter().enumerate() {
            let Some(target_url) = h["url"].as_str() else {
                continue;
            };
            let title = h["title"].as_str().unwrap_or(target_url).to_string();
            let raw_snip = h["snippet"].as_str().unwrap_or("");
            let id = h["url_hash"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("zk-{}", idx + 1));
            let (domain, crumb, fav_char) = extract_domain_and_crumb(target_url);
            let site = domain.split('.').next().unwrap_or("Zinkyte").to_string();
            items.push(ResultItem {
                id,
                url: target_url.to_string(),
                title,
                snippet: highlight(raw_snip, q),
                site,
                domain,
                crumb,
                fav_char,
            });
        }
    }

    let ai = json["summary"]["text"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| AiCard {
            answer: s.to_string(),
            code: None,
        });

    let widget = json.get("widget").and_then(|w| {
        if !w.is_object() {
            return None;
        }
        let title = w["title"]
            .as_str()
            .or_else(|| w["kind"].as_str())
            .unwrap_or("Instant Answer")
            .to_string();
        let sub = w["subtitle"]
            .as_str()
            .unwrap_or("Zinkyte Core")
            .to_string();
        let mut rows = Vec::new();
        if let Some(res) = w["result"].as_str() {
            rows.push(("Result", res.to_string()));
        } else if let Some(val) = w["value"].as_str() {
            rows.push(("Result", val.to_string()));
        }
        if let Some(expr) = w["expression"].as_str() {
            rows.push(("Input", expr.to_string()));
        }
        if rows.is_empty() {
            rows.push(("Source", "Zinkyte API".to_string()));
        }
        Some(Widget { title, sub, rows })
    });

    Some((items, ai, widget, total_hits))
}

pub async fn fetch_zinkyte_clean_view(
    http: &reqwest::Client,
    id: &str,
) -> Option<(String, String, String)> {
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let url = format!("{}/v1/view/{}", api_base(), id);
    let resp = http.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let html = resp.text().await.ok()?;
    let lower = html.to_ascii_lowercase();
    let title = if let (Some(a), Some(b)) = (lower.find("<title>"), lower.find("</title>")) {
        strip_tags(&html[a + 7..b])
    } else {
        "Clean View".to_string()
    };
    let body = if let (Some(a), Some(b)) = (lower.find("<body>"), lower.rfind("</body>")) {
        html[a + 6..b].to_string()
    } else {
        html
    };
    Some((title, "zinkyte-api".to_string(), body))
}
