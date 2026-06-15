use askama::Template;
use axum::{response::Html, routing::get, Router};
use tower_http::services::ServeDir;

#[derive(Template)]
#[template(path = "index.html")]
struct IndexTemplate;

#[derive(Template)]
#[template(path = "privacy.html")]
struct PrivacyTemplate;

async fn index() -> Html<String> {
    Html(IndexTemplate.render().unwrap())
}

async fn privacy() -> Html<String> {
    Html(PrivacyTemplate.render().unwrap())
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();
    let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string());

    let app = Router::new()
        .route("/", get(index))
        .route("/privacy", get(privacy))
        .nest_service("/static", ServeDir::new("static"));

    let listener = tokio::net::TcpListener::bind(&bind_addr).await.unwrap();
    tracing::info!("Listening on {bind_addr}");
    axum::serve(listener, app).await.unwrap();
}
