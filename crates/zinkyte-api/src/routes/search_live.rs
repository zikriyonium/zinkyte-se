//! Ziktiyine-Stream SSR UI for Zinkyte (Chunked HTML + Live Search + Zero-Bloat).
use askama::Template;
use axum::{
    body::Body,
    extract::{Query, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Json, Redirect, Response},
    routing::get,
    Router,
};
use serde::Deserialize;
use std::convert::Infallible;
use std::time::Instant;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tower_http::{
    compression::CompressionLayer,
    services::ServeDir,
    set_header::SetResponseHeaderLayer,
};

use super::search_live::{
    api_base, check_bang, esc, eval_math, fetch_clean_url, fetch_ddg_html, fetch_hn_algolia,
    fetch_suggest, fetch_wiki, fetch_zinkyte_backend, fetch_zinkyte_clean_view, highlight,
    AiCard, ResultItem, Widget,
};

#[derive(Template)]
#[template(path = "home.html")]
struct HomeT;

#[derive(Template)]
#[template(path = "results_head.html")]
struct ResultsHeadT {
    q: String,
    q_enc: String,
    lens: String,
    tabs: [(&'static str, &'static str); 5],
}

#[derive(Template)]
#[template(path = "results_tail.html")]
struct ResultsTailT {
    q_enc: String,
    lens: String,
    page: u32,
    total: String,
    took: String,
    hidden: u32,
    ai: Option<AiCard>,
    widget: Option<Widget>,
    results: Vec<ResultItem>,
}

#[derive(Template)]
#[template(path = "clean_fragment.html")]
struct CleanT {
    title: String,
    domain: String,
    body_html: String,
}

#[derive(Template)]
#[template(path = "info.html")]
struct InfoT {
    title: String,
    heading: String,
    subtitle: String,
    body_html: String,
}

#[derive(Deserialize)]
pub struct SearchQ {
    q: Option<String>,
    lens: Option<String>,
    p: Option<u32>,
}

#[derive(Deserialize)]
pub struct CleanQ {
    id: Option<String>,
    url: Option<String>,
}

#[derive(Deserialize)]
pub struct SuggestQ {
    q: String,
    os: Option<u8>,
}

fn render_html<T: Template>(t: T) -> Response {
    match t.render() {
        Ok(s) => Html(s).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn home() -> Response {
    let mut resp = render_html(HomeT);
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300, stale-while-revalidate=86400"),
    );
    resp
}

async fn health() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        r#"{"status":"ok","engine":"Ziktiyine-Stream","version":"0.3.0"}"#,
    )
}

async fn opensearch(headers: HeaderMap) -> Response {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("zinkyte.zeaipc.in");
    let scheme = if host.starts_with("localhost") || host.starts_with("127.") {
        "http"
    } else {
        "https"
    };
    let base = format!("{scheme}://{host}");
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<OpenSearchDescription xmlns="http://a9.com/-/spec/opensearch/1.1/">
  <ShortName>Zinkyte</ShortName>
  <Description>Zinkyte — Zero-Tracking Search by ZEAIPC</Description>
  <InputEncoding>UTF-8</InputEncoding>
  <Image width="32" height="32" type="image/png">{base}/static/zinkyte-logo.png</Image>
  <Url type="text/html" method="get" template="{base}/search?q={{searchTerms}}"/>
  <Url type="application/x-suggestions+json" method="get" template="{base}/v1/suggest?q={{searchTerms}}&amp;os=1"/>
</OpenSearchDescription>"#
    );
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "application/opensearchdescription+xml; charset=utf-8",
        )],
        xml,
    )
        .into_response()
}

async fn search(State(http): State<reqwest::Client>, Query(p): Query<SearchQ>) -> Response {
    let t0 = Instant::now();
    let q = p.q.unwrap_or_default().trim().to_string();
    if q.is_empty() {
        return Redirect::temporary("/").into_response();
    }
    if let Some(bang_url) = check_bang(&q) {
        return Redirect::temporary(&bang_url).into_response();
    }

    let lens = p.lens.unwrap_or_else(|| "all".into());
    let page = p.p.unwrap_or(1).max(1);
    let q_enc = urlencoding::encode(&q).into_owned();
    let tabs = [
        ("all", "All"),
        ("docs", "Docs & Code"),
        ("indie", "Indie & Forums"),
        ("news", "News"),
        ("enterprise", "Enterprise"),
    ];

    let (tx, rx) = mpsc::channel::<Result<String, Infallible>>(4);

    // Chunk 1: Stream header, search bar & tabs at 0ms
    let head = ResultsHeadT {
        q: q.clone(),
        q_enc: q_enc.clone(),
        lens: lens.clone(),
        tabs,
    };
    if let Ok(head_html) = head.render() {
        let _ = tx.send(Ok(head_html)).await;
    }

    // Chunk 2: Query Zinkyte backend only (no external fallback)
    tokio::spawn(async move {
        let math_ans = eval_math(&q);
        let backend = fetch_zinkyte_backend(&http, &q, &lens, page).await;

        let backend_online = backend.is_some();
        let (mut results, mut ai, mut widget, total_count) = match backend {
            Some((hits, zk_ai, zk_widget, zk_total)) => {
                let matched: Vec<ResultItem> = hits
                    .into_iter()
                    .filter(|h| is_relevant_hit(h, &q))
                    .collect();
                let count = if matched.is_empty() { 0 } else { zk_total as usize };
                (matched, zk_ai, zk_widget, count)
            }
            None => (
                Vec::new(),
                Some(AiCard {
                    answer: "Server Shutdown: Zinkyte search backend is currently offline. Please try again when the server is running.".into(),
                    code: None,
                }),
                Some(Widget {
                    title: "Server Status".into(),
                    sub: "Shutdown / Offline".into(),
                    rows: vec![
                        ("Backend", api_base()),
                        ("Status", "Offline".into()),
                    ],
                }),
                0,
            ),
        };

        if backend_online && results.len() < 5 {
            let need_hn = lens == "indie" || lens == "docs";
            let (ddg, wiki, hn) = tokio::join!(
                fetch_ddg_html(&http, &q),
                fetch_wiki(&http, &q),
                async {
                    if need_hn {
                        fetch_hn_algolia(&http, &q).await
                    } else {
                        Vec::new()
                    }
                }
            );

            let mut seen: std::collections::HashSet<String> =
                results.iter().map(|r| r.url.clone()).collect();
            for item in ddg.into_iter().chain(hn.into_iter()) {
                if seen.insert(item.url.clone()) {
                    results.push(item);
                }
                if results.len() >= 12 {
                    break;
                }
            }

            if let Some((w_title, w_extract, w_url, w_source)) = wiki {
                if ai.is_none() {
                    ai = Some(AiCard {
                        answer: format!("{w_title} — {w_extract}"),
                        code: None,
                    });
                }
                if seen.insert(w_url.clone()) && results.len() < 12 {
                    results.push(ResultItem {
                        id: "wiki-summary".into(),
                        url: w_url,
                        title: format!("{w_title} — {w_source}"),
                        snippet: highlight(&w_extract.chars().take(220).collect::<String>(), &q),
                        site: w_source.into(),
                        domain: "wikipedia.org".into(),
                        crumb: "https://wikipedia.org › wiki".into(),
                        fav_char: "W".into(),
                    });
                }
            }
        }

        if let Some(ans) = math_ans {
            if ai.is_none() {
                ai = Some(AiCard {
                    answer: format!("{q} = {ans}"),
                    code: None,
                });
            }
            if widget.is_none() {
                widget = Some(Widget {
                    title: "Zinkyte Instant Calc".into(),
                    sub: "0ms Local Evaluator".into(),
                    rows: vec![
                        ("Expression", q.clone()),
                        ("Result", ans),
                        ("Mode", "Exact Precision".into()),
                    ],
                });
            }
        } else if !results.is_empty() && widget.is_none() {
            widget = Some(Widget {
                title: "Zinkyte Telemetry".into(),
                sub: "Ziktiyine Stream".into(),
                rows: vec![
                    ("Lens", lens.clone()),
                    ("Trackers", "0 Blocked".into()),
                    ("Engine", "Zinkyte + Rust".into()),
                ],
            });
        }

        let total_n = results.len();
        let took = format!("{:.3}", t0.elapsed().as_secs_f32());
        let tail = ResultsTailT {
            q_enc,
            lens,
            page,
            total: format!("{}", total_count.max(total_n)),
            took,
            hidden: 0,
            ai,
            widget,
            results,
        };
        if let Ok(tail_html) = tail.render() {
            let _ = tx.send(Ok(tail_html)).await;
        }
    });

    let body = Body::from_stream(ReceiverStream::new(rx));
    let mut resp = Response::new(body);
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    resp
}

#[allow(dead_code)]
fn curated_fallback(q: &str, lens: &str) -> (Vec<ResultItem>, Option<AiCard>, Option<Widget>) {
    let ql = q.to_lowercase();
    if ql.contains("rust") || ql.contains("axum") {
        (
            vec![
                ResultItem {
                    id: "rust-async".into(),
                    url: "https://doc.rust-lang.org/book/ch17-00-async-await.html".into(),
                    title: "Asynchronous Programming in Rust — The Rust Book".into(),
                    snippet: highlight(
                        "Rust futures are lazy state machines—they only advance when polled by an executor like Tokio.",
                        q,
                    ),
                    site: "Rust Docs".into(),
                    domain: "doc.rust-lang.org".into(),
                    crumb: "https://doc.rust-lang.org › book › async".into(),
                    fav_char: "R".into(),
                },
                ResultItem {
                    id: "axum-stream".into(),
                    url: "https://docs.rs/axum/latest/axum/body/struct.Body.html".into(),
                    title: "axum::body::Body — Chunked Streaming SSR".into(),
                    snippet: highlight(
                        "Stream HTML headers at 0ms using Body::from_stream while backend shards finish.",
                        q,
                    ),
                    site: "docs.rs".into(),
                    domain: "docs.rs".into(),
                    crumb: "https://docs.rs › axum › body".into(),
                    fav_char: "A".into(),
                },
            ],
            Some(AiCard {
                answer: "Rust async compiles async functions into zero-cost state machines polled by Tokio.".into(),
                code: Some("let stream = Body::from_stream(ReceiverStream::new(rx));".into()),
            }),
            Some(Widget {
                title: "Rust Crate Quick Card".into(),
                sub: "Zinkyte Code Index".into(),
                rows: vec![("Runtime", "Tokio".into()), ("Framework", "Axum 0.7".into())],
            }),
        )
    } else {
        (
            vec![
                ResultItem {
                    id: "zeaipc-main".into(),
                    url: "https://zeaipc.in/".into(),
                    title: format!("{q} — ZEAIPC & Zinkyte Index"),
                    snippet: highlight(
                        "Independent, zero-tracking search powered by Ziktiyine Technology and Rust.",
                        q,
                    ),
                    site: "ZEAIPC".into(),
                    domain: "zeaipc.in".into(),
                    crumb: "https://zeaipc.in › search".into(),
                    fav_char: "Z".into(),
                },
                ResultItem {
                    id: "zeaipc-bot".into(),
                    url: "https://zeaipc.info/".into(),
                    title: "ZinkyteBot & Clean Web Architecture".into(),
                    snippet: highlight(
                        "AI-slop filtering, Hinglish intent understanding, and 0.2s Clean View snapshots.",
                        q,
                    ),
                    site: "ZEAIPC Docs".into(),
                    domain: "zeaipc.info".into(),
                    crumb: "https://zeaipc.info › zinkytebot".into(),
                    fav_char: "D".into(),
                },
            ],
            Some(AiCard {
                answer: format!(
                    "Zinkyte ne \"{}\" ke liye curated results load kiye hain. Bangs try karein: !g, !yt, !gh, !w.",
                    q
                ),
                code: None,
            }),
            Some(Widget {
                title: "Zinkyte Telemetry".into(),
                sub: "Ziktiyine Stream".into(),
                rows: vec![
                    ("Lens", lens.to_string()),
                    ("Trackers", "0 Blocked".into()),
                    ("Engine", "Ziktiyine + Rust".into()),
                ],
            }),
        )
    }
}

async fn clean(State(http): State<reqwest::Client>, Query(c): Query<CleanQ>) -> Response {
    if let Some(id) = c.id.as_deref() {
        if let Some((title, domain, body_html)) = fetch_zinkyte_clean_view(&http, id).await {
            return render_html(CleanT {
                title,
                domain,
                body_html,
            });
        }
    }
    let id = c.id.as_deref().unwrap_or("");
    let builtin = match id {
        "rust-async" => Some((
            "Asynchronous Programming in Rust".to_string(),
            "doc.rust-lang.org".to_string(),
            "<p>Rust futures are lazy state machines—zero hidden runtime allocations. Paired with Axum's chunked streaming, headers arrive at 0ms while search results stream behind them.</p>".to_string(),
        )),
        "zeaipc-main" => Some((
            "ZEAIPC — Ziktiyine Technology".to_string(),
            "zeaipc.in".to_string(),
            "<p>Zinkyte is ZEAIPC's independent search engine built in pure Rust with zero-tracking, Hinglish support, and Clean View snapshots.</p>".to_string(),
        )),
        "zeaipc-bot" => Some((
            "ZinkyteBot Crawler Spec".to_string(),
            "zeaipc.info".to_string(),
            "<p>ZinkyteBot respects robots.txt, strips ad trackers, and scores pages for originality to filter out SEO farms.</p>".to_string(),
        )),
        _ => None,
    };

    if let Some((title, domain, body_html)) = builtin {
        return render_html(CleanT {
            title,
            domain,
            body_html,
        });
    }

    if let Some(raw_url) = c.url.as_deref() {
        if let Some((title, domain, body_html)) = fetch_clean_url(&http, raw_url).await {
            return render_html(CleanT {
                title,
                domain,
                body_html,
            });
        }
        return render_html(CleanT {
            title: "Clean View Unavailable".into(),
            domain: "zinkyte".into(),
            body_html: format!(
                "<p>Target page blocked direct reader fetch. <a href=\"{}\" target=\"_blank\" rel=\"noreferrer noopener\">Open original link →</a></p>",
                esc(raw_url)
            ),
        });
    }

    render_html(CleanT {
        title: "Clean View".into(),
        domain: "zinkyte".into(),
        body_html: "<p>Select any result's Clean View button to read without ads or trackers.</p>".into(),
    })
}

async fn suggest(State(http): State<reqwest::Client>, Query(s): Query<SuggestQ>) -> Response {
    let q = s.q.trim().to_string();
    if q.is_empty() {
        if s.os == Some(1) {
            return Json(serde_json::json!([q, []])).into_response();
        }
        return Json(Vec::<String>::new()).into_response();
    }

    let mut items = fetch_suggest(&http, &q).await;
    if items.is_empty() {
        let ql = q.to_lowercase();
        let pool = [
            "rust async kaise kaam karta hai",
            "rust tantivy bm25 search",
            "python list sort example",
            "best coding laptop under 40k india",
            "भारत की राजधानी",
            "zikriyondb rust embedded sql",
        ];
        items = pool
            .iter()
            .filter(|item| item.to_lowercase().contains(&ql))
            .map(|x| (*x).to_string())
            .collect();
    }

    if s.os == Some(1) {
        Json(serde_json::json!([q, items])).into_response()
    } else {
        Json(items).into_response()
    }
}

async fn zinkyte_bot_page() -> Response {
    render_html(InfoT {
        title: "ZinkyteBot — Zinkyte Search".into(),
        heading: "ZinkyteBot & Ziktiyine Indexer".into(),
        subtitle: "Zero-tracking web crawler & AI-slop filter by ZEAIPC".into(),
        body_html: r#"
<h3>How Zinkyte Works</h3>
<ul>
  <li><b>Ziktiyine Chunked Stream:</b> Header aur search bar 0ms mein stream hote hain, jabki live results aur Wikipedia knowledge cards background mein stream hote hain.</li>
  <li><b>Zero Tracking:</b> Koi user cookie, fingerprinting, ya IP profiling store nahi hoti.</li>
  <li><b>Bangs Support:</b> Direct jump ke liye <code>!g</code> (Google), <code>!yt</code> (YouTube), <code>!gh</code> (GitHub), <code>!w</code> (Wikipedia), <code>!crates</code>, <code>!npm</code>, <code>!maps</code> use karein.</li>
  <li><b>Clean View:</b> Kisi bhi result par <em>Clean View</em> click karke ads aur scripts ke bina article padhein.</li>
</ul>
<h3>Set Zinkyte as Default Search Engine</h3>
<p>Apne browser (Chrome, Brave, Edge, Firefox) ki Search Engine settings mein yeh URL add karein:</p>
<pre><code>https://zinkyte.zeaipc.in/search?q=%s</code></pre>
"#
        .into(),
    })
}

async fn api_docs_page() -> Response {
    render_html(InfoT {
        title: "API Reference — Zinkyte Search".into(),
        heading: "Zinkyte Public Endpoints".into(),
        subtitle: "OpenSearch, Live Suggestions & Clean View API".into(),
        body_html: r#"
<h3>Available Endpoints</h3>
<ul>
  <li><code>GET /search?q=&lt;query&gt;&amp;lens=all|docs|indie|news|enterprise&amp;p=1</code> — Chunked HTML SSR search results + Instant Math + Bangs.</li>
  <li><code>GET /v1/suggest?q=&lt;query&gt;</code> — Autocomplete JSON array (<code>&amp;os=1</code> for OpenSearch format).</li>
  <li><code>GET /clean?url=&lt;encoded_url&gt;</code> — Ad-free reader HTML fragment.</li>
  <li><code>GET /opensearch.xml</code> — Dynamic OpenSearch descriptor for 1-click browser integration.</li>
  <li><code>GET /health</code> — Service health JSON.</li>
</ul>
"#
        .into(),
    })
}

fn hdr(name: &'static str, v: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(
        HeaderName::from_static(name),
        HeaderValue::from_static(v),
    )
}

pub fn router(http: reqwest::Client) -> Router {
    Router::new()
        .route("/", get(home))
        .route("/search", get(search))
        .route("/clean", get(clean))
        .route("/v1/suggest", get(suggest))
        .route("/opensearch.xml", get(opensearch))
        .route("/zinkyte-bot", get(zinkyte_bot_page))
        .route("/v1/docs", get(api_docs_page))
        .route("/health", get(health))
        .nest_service("/static", ServeDir::new("crates/zinkyte-api/static"))
        .with_state(http)
        .layer(CompressionLayer::new())
        .layer(hdr(
            "content-security-policy",
            "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
        ))
        .layer(hdr("referrer-policy", "no-referrer"))
        .layer(hdr("x-content-type-options", "nosniff"))
        .layer(hdr("x-frame-options", "DENY"))
}

fn is_relevant_hit(item: &ResultItem, q: &str) -> bool {
    let terms: Vec<String> = q
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
        .filter(|w| w.chars().count() >= 2)
        .collect();
    if terms.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {}",
        item.title.to_lowercase(),
        item.url.to_lowercase(),
        item.snippet.to_lowercase()
    );
    terms.iter().any(|t| hay.contains(t))
}
