//! Ziktiyine-Stream SSR UI for Zinkyte (Chunked HTML + Edge Cache + Zero-Bloat).
use askama::Template;
use axum::{
    body::Body,
    extract::Query,
    http::{header, HeaderName, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Json, Response},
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
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};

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
pub struct AiCard { pub answer: String, pub code: Option<String> }
pub struct Widget { pub title: String, pub sub: String, pub rows: Vec<(&'static str, String)> }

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
struct CleanT { title: String, domain: String, body_html: String }

#[derive(Deserialize)]
pub struct SearchQ { q: Option<String>, lens: Option<String>, lang: Option<String>, p: Option<u32> }
#[derive(Deserialize)]
pub struct CleanQ { id: String }
#[derive(Deserialize)]
pub struct SuggestQ { q: String }

fn render_html<T: Template>(t: T) -> impl IntoResponse {
    match t.render() {
        Ok(s) => Html(s).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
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

async fn home() -> impl IntoResponse {
    let mut resp = render_html(HomeT).into_response();
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300, stale-while-revalidate=86400"),
    );
    resp
}

async fn search(Query(p): Query<SearchQ>) -> Response {
    let t0 = Instant::now();
    let q = p.q.unwrap_or_default().trim().to_string();
    let lens = p.lens.unwrap_or_else(|| "all".into());
    let _lang = p.lang;
    let page = p.p.unwrap_or(1).max(1);
    let q_enc = urlencoding::encode(&q).into_owned();
    let tabs = [("all","All"),("docs","Docs & Code"),("indie","Indie & Forums"),("news","News"),("enterprise","Enterprise")];

    let (tx, rx) = mpsc::channel::<Result<String, Infallible>>(4);

    // Chunk 1: Stream header, search bar & tabs immediately (0ms FCP)
    let head = ResultsHeadT { q: q.clone(), q_enc: q_enc.clone(), lens: lens.clone(), tabs };
    if let Ok(head_html) = head.render() {
        let _ = tx.send(Ok(head_html)).await;
    }

    // Chunk 2: Query index / build results & stream tail
    tokio::spawn(async move {
        let (results, ai, widget, hidden) = query_demo_index(&q, &lens);
        let took = format!("{:.3}", t0.elapsed().as_secs_f32());
        let tail = ResultsTailT {
            q_enc,
            lens,
            page,
            total: format!("{}", results.len() * 4200 + 180),
            took,
            hidden,
            ai,
            widget,
            results,
        };
        if let Ok(tail_html) = tail.render() {
            let _ = tx.send(Ok(tail_html)).await;
        }
    });

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Ziktiyine-Stream", "chunked")
        .body(Body::from_stream(ReceiverStream::new(rx)))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn query_demo_index(q: &str, lens: &str) -> (Vec<ResultItem>, Option<AiCard>, Option<Widget>, u32) {
    let ql = q.to_lowercase();
    if ql.contains("rust") || ql.contains("tantivy") {
        (
            vec![
                ResultItem {
                    id: "rust-async".into(),
                    url: "https://doc.rust-lang.org/book/".into(),
                    title: "Asynchronous Programming in Rust — Official Guide".into(),
                    snippet: highlight("Zero-cost futures, Tokio runtime, and async/await explained cleanly without runtime bloat.", q),
                    site: "Rust Lang".into(), domain: "doc.rust-lang.org".into(),
                    crumb: "https://doc.rust-lang.org › book › async".into(), fav_char: "R".into(),
                },
                ResultItem {
                    id: "tantivy-docs".into(),
                    url: "https://docs.rs/tantivy".into(),
                    title: "tantivy — Sub-20ms Rust Full-Text Search Engine".into(),
                    snippet: highlight("Memory-mapped BM25 inverted index library powering Zinkyte Search.", q),
                    site: "Docs.rs".into(), domain: "docs.rs".into(),
                    crumb: "https://docs.rs › tantivy › latest".into(), fav_char: "D".into(),
                },
            ],
            Some(AiCard {
                answer: "Rust mein async/await state-machines par kaam karta hai (zero heap allocation per poll) aur Tokio/Axum ke saath chunked HTML streaming support karta hai.".into(),
                code: Some("let stream = ReceiverStream::new(rx);
Body::from_stream(stream)".into()),
            }),
            Some(Widget {
                title: "Rust + Ziktiyine".into(), sub: "Production Stack".into(),
                rows: vec![("Runtime", "Tokio + Axum".into()), ("Index", "Tantivy BM25".into()), ("Control DB", "ZikriyonDB v2.6".into())],
            }),
            6,
        )
    } else if ql.contains("python") || ql.contains("sort") {
        (
            vec![
                ResultItem {
                    id: "py-sort".into(),
                    url: "https://docs.python.org/3/howto/sorting.html".into(),
                    title: "Sorting Techniques — Python 3 Documentation".into(),
                    snippet: highlight("Use list.sort() for in-place sorting or sorted() to return a new sorted list.", q),
                    site: "Python.org".into(), domain: "docs.python.org".into(),
                    crumb: "https://docs.python.org › 3 › howto › sorting".into(), fav_char: "P".into(),
                },
                ResultItem {
                    id: "py-hinglish".into(),
                    url: "https://zeaipc.info/".into(),
                    title: "Python List Sort Kaise Karein — Hinglish Guide".into(),
                    snippet: highlight("In-place sort() aur sorted() ke practical examples bina ad clutter ke.", q),
                    site: "ZEAIPC Docs".into(), domain: "zeaipc.info".into(),
                    crumb: "https://zeaipc.info › guides › python-sort".into(), fav_char: "Z".into(),
                },
            ],
            Some(AiCard {
                answer: "Python mein list.sort() original list ko modify karta hai, jabki sorted(list) ek nayi sorted list return karta hai.".into(),
                code: Some("nums = [5, 1, 9]
nums.sort()  # [1, 5, 9]".into()),
            }),
            Some(Widget {
                title: "Python Timsort".into(), sub: "Complexity".into(),
                rows: vec![("Worst Case", "O(n log n)".into()), ("In-Place", "list.sort()".into()), ("New List", "sorted()".into())],
            }),
            9,
        )
    } else {
        (
            vec![
                ResultItem {
                    id: "zeaipc-main".into(),
                    url: "https://zeaipc.in/".into(),
                    title: format!("{} — Zinkyte Verified Result", if q.is_empty() { "Zinkyte Search" } else { q }),
                    snippet: highlight("Independent, zero-tracking web index powered by Ziktiyine Technology and ZikriyonDB.", q),
                    site: "ZEAIPC".into(), domain: "zeaipc.in".into(),
                    crumb: "https://zeaipc.in › search".into(), fav_char: "Z".into(),
                },
                ResultItem {
                    id: "zeaipc-bot".into(),
                    url: "https://zeaipc.info/".into(),
                    title: "ZinkyteBot & Clean Web Architecture".into(),
                    snippet: highlight("AI-slop filtering, Hinglish intent understanding, and 0.2s Clean View snapshots.", q),
                    site: "ZEAIPC Docs".into(), domain: "zeaipc.info".into(),
                    crumb: "https://zeaipc.info › zinkytebot".into(), fav_char: "D".into(),
                },
            ],
            Some(AiCard {
                answer: format!("Zinkyte ne "{}" ke liye verified sources scan kiye hain aur spam/AI-slop pages filter kar diye hain.", if q.is_empty() { "Zinkyte" } else { q }),
                code: None,
            }),
            Some(Widget {
                title: "Zinkyte Telemetry".into(), sub: "Ziktiyine Stream".into(),
                rows: vec![("Lens", lens.to_string()), ("Trackers", "0 Blocked".into()), ("Engine", "Ziktiyine + Rust".into())],
            }),
            12,
        )
    }
}

async fn clean(Query(c): Query<CleanQ>) -> impl IntoResponse {
    let (title, domain, body_html) = match c.id.as_str() {
        "rust-async" => (
            "Asynchronous Programming in Rust",
            "doc.rust-lang.org",
            "<p>Rust futures are lazy state machines—zero hidden runtime allocations. Paired with Axum's chunked streaming, headers arrive at 0ms while search results stream behind them.</p>",
        ),
        "py-sort" | "py-hinglish" => (
            "Python List Sorting Guide",
            "docs.python.org",
            "<p>Use <b>list.sort()</b> when you want in-place sorting with zero extra memory. Use <b>sorted(iterable)</b> when you need a fresh sorted copy.</p>",
        ),
        _ => (
            "Zinkyte Clean View Snapshot",
            "zeaipc.in",
            "<p>Distraction-free, zero-ad reader snapshot served directly from Zinkyte's cache with 94% mobile data saved.</p>",
        ),
    };
    render_html(CleanT { title: title.into(), domain: domain.into(), body_html: body_html.into() })
}

async fn suggest(Query(s): Query<SuggestQ>) -> Json<Vec<String>> {
    let q = s.q.trim().to_lowercase();
    let pool = [
        "rust async kaise kaam karta hai",
        "rust tantivy bm25 search",
        "python list sort example",
        "python me list sort kaise kare",
        "best coding laptop under 40k india",
        "भारत की राजधानी",
        "zikriyondb rust embedded sql",
    ];
    let matches: Vec<String> = pool
        .iter()
        .filter(|item| item.to_lowercase().contains(&q))
        .map(|s| (*s).to_string())
        .collect();
    Json(matches)
}

fn hdr(name: &'static str, v: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(HeaderName::from_static(name), HeaderValue::from_static(v))
}

pub fn router() -> Router {
    Router::new()
        .route("/", get(home))
        .route("/search", get(search))
        .route("/clean", get(clean))
        .route("/v1/suggest", get(suggest))
        .route_service("/opensearch.xml", ServeFile::new("crates/zinkyte-api/static/opensearch.xml"))
        .nest_service("/static", ServeDir::new("crates/zinkyte-api/static"))
        .layer(CompressionLayer::new())
        .layer(hdr("content-security-policy", "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"))
        .layer(hdr("referrer-policy", "no-referrer"))
        .layer(hdr("x-content-type-options", "nosniff"))
        .layer(hdr("x-frame-options", "DENY"))
}
