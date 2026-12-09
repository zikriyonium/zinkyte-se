//! Server-rendered UI for Zinkyte. Wire `router()` into your main Axum app.
//! Cargo: axum, askama, serde, tokio, tower-http (fs, set-header), urlencoding.
use askama::Template;
use axum::{
    extract::Query,
    http::{header, HeaderName, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Json},
    routing::get,
    Router,
};
use serde::Deserialize;
use std::time::Instant;
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

pub struct ResultItem {
    pub id: String,
    pub url: String,
    pub title: String,
    pub snippet: String, // HTML-escaped, keywords wrapped in <b>
    pub site: String,
    pub domain: String,
    pub crumb: String,
    pub favicon: String, // self-hosted proxy path, never a third-party URL
}
pub struct AiCard { pub answer: String, pub code: Option<String> }
pub struct Widget { pub title: String, pub body: String }

#[derive(Template)]
#[template(path = "home.html")]
struct HomeT;

#[derive(Template)]
#[template(path = "results.html")]
struct ResultsT {
    q: String,
    q_enc: String,
    lens: String,
    page: u32,
    total: String,
    took: String,
    hidden: u32,
    tabs: [(&'static str, &'static str); 5],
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

fn html<T: Template>(t: T) -> impl IntoResponse {
    match t.render() {
        Ok(s) => Html(s).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Escape first, then bold matched terms (safe for `|safe` in the template).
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

async fn home() -> impl IntoResponse { html(HomeT) }

async fn search(Query(p): Query<SearchQ>) -> impl IntoResponse {
    let t0 = Instant::now();
    let q = p.q.unwrap_or_default().trim().to_string();
    let lens = p.lens.unwrap_or_else(|| "all".into());
    let _lang = p.lang;
    let page = p.p.unwrap_or(1).max(1);
    // TODO: replace with the real index/ranking call (crates/zinkyte-core).
    let results: Vec<ResultItem> = vec![];
    let took = format!("{:.3}", t0.elapsed().as_secs_f32());
    html(ResultsT {
        q_enc: urlencoding::encode(&q).into_owned(),
        q, lens, page,
        total: results.len().to_string(),
        took,
        hidden: 0,
        tabs: [("all","All"),("docs","Docs & Code"),("indie","Indie & Forums"),("news","News"),("enterprise","Enterprise")],
        ai: None,
        widget: None,
        results,
    })
}

async fn clean(Query(c): Query<CleanQ>) -> impl IntoResponse {
    // TODO: load sanitized snapshot for c.id from the document store.
    html(CleanT { title: format!("Document {}", esc(&c.id)), domain: String::new(), body_html: "<p>Snapshot not available.</p>".into() })
}

async fn suggest(Query(s): Query<SuggestQ>) -> Json<Vec<String>> {
    // TODO: prefix lookup against the suggest index.
    let _ = s.q;
    Json(vec![])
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
        .route_service("/opensearch.xml", tower_http::services::ServeFile::new("crates/zinkyte-api/static/opensearch.xml"))
        .nest_service("/static", ServeDir::new("crates/zinkyte-api/static"))
        .layer(hdr("content-security-policy", "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"))
        .layer(hdr("referrer-policy", "no-referrer"))
        .layer(hdr("x-content-type-options", "nosniff"))
        .layer(hdr("x-frame-options", "DENY"))
        .layer(hdr(header::CACHE_CONTROL.as_str(), "no-store"))
}
