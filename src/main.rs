use askama::Template;
use axum::{
    extract::Request,
    http::{header, HeaderName, HeaderValue},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
    Router,
};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

/// Sent on every response. The CSP allows no inline styles or scripts: keep CSS in static/.
const SECURITY_HEADERS: [(HeaderName, &str); 5] = [
    (
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; style-src 'self'; img-src 'self'; base-uri 'none'; \
         form-action 'none'; frame-ancestors 'none'",
    ),
    (header::STRICT_TRANSPORT_SECURITY, "max-age=86400"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (header::X_FRAME_OPTIONS, "DENY"),
    (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
];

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

/// Permanently redirect www.mcjel.com to the apex domain, keeping path and query.
async fn redirect_www(req: Request, next: Next) -> Response {
    let is_www = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h.eq_ignore_ascii_case("www.mcjel.com"));
    if is_www {
        let path = req.uri().path_and_query().map_or("/", |p| p.as_str());
        return Redirect::permanent(&format!("https://mcjel.com{path}")).into_response();
    }
    next.run(req).await
}

fn app() -> Router {
    let router = Router::new()
        .route("/", get(index))
        .route("/privacy", get(privacy))
        .nest_service("/static", ServeDir::new("static"))
        .layer(middleware::from_fn(redirect_www));
    SECURITY_HEADERS
        .into_iter()
        .fold(router, |router, (name, value)| {
            router.layer(SetResponseHeaderLayer::overriding(
                name,
                HeaderValue::from_static(value),
            ))
        })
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
    use super::{app, SECURITY_HEADERS};
    use axum::{
        body::{to_bytes, Body},
        http::{
            header::{CONTENT_TYPE, HOST, LOCATION},
            Request, StatusCode,
        },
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
        assert!(
            !body.contains("mailto:"),
            "privacy page contains a mailto: link"
        );
        assert!(
            !body.contains('@'),
            "privacy page contains an '@' (email address?)"
        );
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
            assert!(
                ctype.starts_with(expected),
                "{path}: content-type was {ctype}"
            );
        }
    }

    #[tokio::test]
    async fn unknown_route_is_404() {
        assert_eq!(get("/nope").await.0, StatusCode::NOT_FOUND);
        assert_eq!(get("/static/missing.css").await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn security_headers_on_every_response() {
        for uri in ["/", "/privacy", "/static/style.css", "/nope"] {
            let req = Request::get(uri).body(Body::empty()).unwrap();
            let res = app().oneshot(req).await.unwrap();
            for (name, value) in SECURITY_HEADERS {
                assert_eq!(res.headers().get(&name).unwrap(), value, "{uri}: {name}");
            }
        }
    }

    /// The CSP blocks inline styles and scripts, so a page using them would render broken.
    #[tokio::test]
    async fn pages_have_no_inline_styles_or_scripts() {
        for uri in ["/", "/privacy"] {
            let (_, _, body) = get(uri).await;
            for banned in ["<style", "style=", "<script"] {
                assert!(!body.contains(banned), "{uri} contains {banned}");
            }
        }
    }

    #[tokio::test]
    async fn www_redirects_to_apex() {
        let req = Request::get("/privacy?a=1")
            .header(HOST, "www.mcjel.com")
            .body(Body::empty())
            .unwrap();
        let res = app().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(res.headers()[LOCATION], "https://mcjel.com/privacy?a=1");
    }

    /// ServeDir must not serve files outside static/ (e.g. .env next to it).
    #[tokio::test]
    async fn static_rejects_path_traversal() {
        for path in [
            "/static/../.env",
            "/static/%2e%2e/.env",
            "/static/..%2fCargo.toml",
        ] {
            let (status, _, body) = get(path).await;
            assert_ne!(status, StatusCode::OK, "{path} was served");
            assert!(!body.contains("BIND_ADDR"), "{path} leaked .env");
        }
    }
}
