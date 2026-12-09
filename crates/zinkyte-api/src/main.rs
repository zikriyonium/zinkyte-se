mod routes;

use std::net::SocketAddr;

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind port");

    println!("Zinkyte (Ziktiyine Stream) listening on http://{addr}");
    axum::serve(listener, routes::ui::router())
        .await
        .expect("server error");
}
