use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderName, HeaderValue, Method, header};
use axum::routing::{delete, get, post, put};
use tower_http::cors::{Any, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::state::AppState;

mod apps;
mod backups;
mod collections;
mod designs;
mod diagnostics;
mod duplicates;
mod files;
mod fs;
mod import;
mod info;
mod libraries;
mod local;
mod previews;
mod relink;
mod session;
mod storage;
mod tags;
mod tokens;
mod transfer;
mod update;

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/info", get(info::info))
        .route("/session", get(session::session))
        .route("/login", post(session::login))
        .route("/logout", post(session::logout))
        .route("/password", put(session::set_password))
        .route(
            "/settings",
            get(session::get_settings).put(session::put_settings),
        )
        .route(
            "/themes",
            get(session::list_themes).post(session::save_theme),
        )
        .route("/themes/{id}", delete(session::delete_theme))
        .route("/tokens", get(tokens::list).post(tokens::create))
        .route("/tokens/{id}", delete(tokens::revoke))
        .route("/diagnostics", get(diagnostics::download))
        .route("/backups", get(backups::get).post(backups::create))
        .route("/backups/settings", put(backups::set_settings))
        .route("/backups/{name}", get(backups::download))
        .route("/client-error", post(diagnostics::client_error))
        .route("/update", get(update::get))
        .route("/update/check", post(update::check))
        .route("/update/settings", put(update::set_settings))
        .route("/update/install", post(update::install))
        .route("/storage", get(storage::get))
        .route("/storage/{kind}", put(storage::set))
        .route("/libraries", get(libraries::list).post(libraries::create))
        .route(
            "/libraries/grouping-preview",
            post(libraries::grouping_preview),
        )
        .route("/fs/dirs", get(fs::browse))
        .route(
            "/libraries/{id}",
            get(libraries::get)
                .patch(libraries::update)
                .delete(libraries::remove),
        )
        .route("/libraries/{id}/folders", get(libraries::folders))
        .route("/libraries/{id}/problems", get(libraries::problems))
        .route(
            "/libraries/{id}/problems/ack",
            post(libraries::acknowledge_problems),
        )
        .route(
            "/libraries/{id}/folder-grouping",
            put(libraries::set_folder_grouping),
        )
        .route(
            "/libraries/{id}/folder-grouping/diff",
            post(libraries::folder_grouping_diff),
        )
        .route("/libraries/{id}/scan", post(libraries::scan))
        .route(
            "/libraries/{id}/folder-grouping/move",
            post(libraries::move_folder_setting),
        )
        .route(
            "/libraries/{id}/folder-tags/preview",
            post(libraries::folder_tag_preview),
        )
        .route(
            "/libraries/{id}/folder-tags/remove",
            post(libraries::folder_tags_remove),
        )
        .route(
            "/libraries/{id}/removal-impact",
            get(libraries::removal_impact),
        )
        .route(
            "/libraries/{id}/reprocess",
            post(previews::reprocess_library),
        )
        .route("/files/{id}/preview", get(previews::get))
        .route("/files/{id}/download", get(files::download))
        .route("/files/{id}/view", get(files::view))
        .route("/files/{id}/open", post(local::open_file))
        .route("/files/{id}/link", post(apps::link))
        .route("/fetch/{ticket}/{name}", get(apps::fetch))
        .route("/programs", get(apps::list))
        .route(
            "/programs/settings",
            get(apps::settings).put(apps::set_settings),
        )
        .route("/programs/suggestions", get(apps::suggestions))
        .route("/duplicates", get(duplicates::overview))
        .route("/duplicates/ignore", post(duplicates::ignore))
        .route("/duplicates/unignore", post(duplicates::unignore))
        .route("/duplicates/remove", post(duplicates::remove))
        .route("/files/missing", get(relink::missing))
        .route("/files/missing/forget", post(relink::forget))
        .route("/files/{id}/candidates", get(relink::candidates))
        .route("/files/{id}/relink", post(relink::relink))
        .route("/files/{id}", delete(transfer::delete_file))
        .route(
            "/upload",
            post(transfer::upload).layer(DefaultBodyLimit::max(
                usize::try_from(state.cfg.upload_max_size).unwrap_or(usize::MAX),
            )),
        )
        .route("/designs/{id}/download", get(transfer::download_design))
        .route("/designs/{id}/manifest", get(transfer::manifest))
        .route(
            "/files/{id}/client-preview",
            post(previews::upload_client).layer(DefaultBodyLimit::max(
                state.cfg.client_preview_max_bytes as usize + 1024,
            )),
        )
        .route("/files/{id}/reprocess", post(previews::reprocess_file))
        .route("/reprocess", post(previews::reprocess_all))
        .route("/queue/visible", post(previews::set_visible))
        .route("/catalog", get(designs::catalog))
        .route("/designs", get(designs::list))
        .route("/designs/merge", post(designs::merge))
        .route("/designs/tags", post(tags::apply))
        .route(
            "/designs/{id}",
            get(designs::detail)
                .patch(designs::update)
                .delete(transfer::delete_design),
        )
        .route("/designs/{id}/split", post(designs::split))
        .route("/designs/{id}/split-preview", get(designs::split_preview))
        .route("/designs/{id}/unpin", post(designs::unpin))
        .route("/designs/{id}/neighbours", get(designs::neighbours))
        .route(
            "/designs/{id}/favorite",
            put(designs::set_favorite).delete(designs::unset_favorite),
        )
        .route(
            "/collections",
            get(collections::list).post(collections::create),
        )
        .route(
            "/collections/{id}",
            get(collections::get)
                .patch(collections::update)
                .delete(collections::remove),
        )
        .route("/collections/{id}/items", post(collections::add_items))
        .route(
            "/collections/{id}/items/remove",
            post(collections::remove_items),
        )
        .route("/collections/{id}/order", put(collections::reorder))
        .route("/tags", get(tags::list))
        .route("/tags/rename", post(tags::rename))
        .route("/tags/merge", post(tags::merge));

    let api = api
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::auth::guard,
        ))
        .layer(axum::middleware::from_fn(log_requests));

    // API for external tools: API token only, open to any origin (no cookies involved,
    // so CORS cannot be abused against a browser session). CORS wraps the token check,
    // so error responses carry the headers too and the tool can show them.
    let v1 = Router::new()
        .route("/ping", get(import::ping))
        .route(
            "/import",
            post(import::import).layer(DefaultBodyLimit::max(
                usize::try_from(state.cfg.upload_max_size).unwrap_or(usize::MAX),
            )),
        )
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::auth::bearer_guard,
        ))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods([Method::GET, Method::POST])
                .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
                .allow_private_network(true)
                .max_age(std::time::Duration::from_secs(3600)),
        )
        .layer(axum::middleware::from_fn(log_requests));

    Router::new()
        .nest("/api/v1", v1)
        .nest("/api", api)
        .fallback(crate::web::static_handler)
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(crate::web::CSP),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("same-origin"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-frame-options"),
            HeaderValue::from_static("DENY"),
        ))
        .with_state(state)
}

/// Server errors and slow requests go to the log with method, path and duration.
async fn log_requests(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let (method, path) = (req.method().clone(), req.uri().path().to_string());
    let start = std::time::Instant::now();
    let resp = next.run(req).await;
    let secs = start.elapsed().as_secs_f64();
    if resp.status().is_server_error() {
        tracing::error!("{method} /api{path} -> {} in {secs:.1}s", resp.status());
    } else if secs > 10.0 {
        tracing::warn!(
            "slow request: {method} /api{path} -> {} in {secs:.1}s",
            resp.status()
        );
    }
    resp
}
