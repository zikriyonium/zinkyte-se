mod routes;

use std::net::SocketAddr;
use std::time::Duration;

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);

    let http = reqwest::Client::builder()
        .timeout(Duration::from_millis(2600))
        .connect_timeout(Duration::from_millis(1200))
        .user_agent("Mozilla/5.0 (compatible; ZinkyteBot/1.0; +https://zeaipc.info/zinkytebot)")
        .build()
        .expect("failed to build HTTP client");

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind port");

    println!("Zinkyte (Ziktiyine Stream) listening on http://{addr}");
    axum::serve(listener, routes::ui::router(http))
        .await
        .expect("server error");
}
