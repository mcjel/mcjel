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

fn app() -> Router {
    Router::new()
        .route("/", get(index))
        .route("/privacy", get(privacy))
        .nest_service("/static", ServeDir::new("static"))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();
    // Loopback by default; the Dockerfile sets BIND_ADDR=0.0.0.0:8080 for Cloud Run.
    let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".to_string());

    let listener = tokio::net::TcpListener::bind(&bind_addr).await.unwrap();
    tracing::info!("Listening on {bind_addr}");
    axum::serve(listener, app()).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::app;
    use axum::{
        body::{to_bytes, Body},
        http::{header::CONTENT_TYPE, Request, StatusCode},
    };
    use tower::ServiceExt;

    /// Send a GET through the router in-process (no socket) and return status, content-type, body.
    async fn get(uri: &str) -> (StatusCode, String, String) {
        let res = app()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let ctype = res
            .headers()
            .get(CONTENT_TYPE)
            .map(|v| v.to_str().unwrap().to_string())
            .unwrap_or_default();
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, ctype, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn index_renders() {
        let (status, ctype, body) = get("/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(ctype.starts_with("text/html"), "content-type was {ctype}");
        assert!(body.contains("<title>McJEL - Software Development</title>"));
    }

    #[tokio::test]
    async fn privacy_renders() {
        let (status, ctype, body) = get("/privacy").await;
        assert_eq!(status, StatusCode::OK);
        assert!(ctype.starts_with("text/html"), "content-type was {ctype}");
        assert!(body.contains("<h1>Privacy Policy</h1>"));
    }

    /// Regression guard for 1d9bab7: the privacy page must not publish an email address.
    #[tokio::test]
    async fn privacy_has_no_email_address() {
        let (_, _, body) = get("/privacy").await;
        assert!(!body.contains("mailto:"), "privacy page contains a mailto: link");
        assert!(!body.contains('@'), "privacy page contains an '@' (email address?)");
    }

    #[tokio::test]
    async fn static_assets_are_served() {
        for (path, expected) in [
            ("/static/style.css", "text/css"),
            ("/static/logo.png", "image/png"),
            ("/static/favicon.jpg", "image/jpeg"),
        ] {
            let (status, ctype, _) = get(path).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert!(ctype.starts_with(expected), "{path}: content-type was {ctype}");
        }
    }

    #[tokio::test]
    async fn unknown_route_is_404() {
        assert_eq!(get("/nope").await.0, StatusCode::NOT_FOUND);
        assert_eq!(get("/static/missing.css").await.0, StatusCode::NOT_FOUND);
    }

    /// ServeDir must not serve files outside static/ (e.g. .env next to it).
    #[tokio::test]
    async fn static_rejects_path_traversal() {
        for path in ["/static/../.env", "/static/%2e%2e/.env", "/static/..%2fCargo.toml"] {
            let (status, _, body) = get(path).await;
            assert_ne!(status, StatusCode::OK, "{path} was served");
            assert!(!body.contains("BIND_ADDR"), "{path} leaked .env");
        }
    }
}
