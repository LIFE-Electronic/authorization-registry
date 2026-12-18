use crate::error::{AppError, ErrorResponse};
use crate::services::ishare_provider::OAuthRequestForm;
use crate::{services::server_token::ServerToken, AppState};
use anyhow::Context;
use axum::extract::Query;
use axum::response::Redirect;
use axum::Json;
use axum::{
    extract::Host,
    extract::State,
    http::HeaderMap,
    routing::{get, post},
    Form, Router,
};
use axum_extra::extract::WithRejection;
mod login_redirect;
mod pkce;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use utoipa::ToSchema;

pub fn get_connect_routes() -> Router<AppState> {
    let router = Router::new()
        .route("/machine/token", post(get_machine_token))
        .route("/human/auth_params", get(get_auth_params))
        .route("/human/auth", get(get_auth).post(post_auth))
        .route("/human/logout", get(get_logout))
        .route("/human/auth/code", get(get_auth_callback))
        .route("/human/exchange", axum::routing::post(exchange_login));

    return router;
}

fn get_server_base_url(
    headers: HeaderMap,
    host: String,
    deploy_route: &str,
) -> Result<String, AppError> {
    let scheme = match headers.get("X-Forwarded-Proto") {
        None => "http://".to_string(),
        Some(s) => {
            s.to_str()
                .context("error converting to string")?
                .to_string()
                + "://"
        }
    };
    let server_base_url = [scheme, host, deploy_route.to_owned()].join("");

    return Ok(server_base_url);
}

#[derive(Deserialize, Serialize)]
struct AuthQuery {
    redirect_uri: String,
    state: String,
    code_challenge: String,
    code_challenge_method: String,
}

/// Initiate iSHARE H2M flow by redirecting to the iSHARE identity provider
#[utoipa::path(
    get,
    path = "/connect/human/auth",
    tag = "Authentication",
    params(
        ("redirect_uri" = String, Query, description = "URL to redirect back to after authentication"),
        ("state" = String, Query), ("code_challenge" = String, Query), ("code_challenge_method" = String, Query, description = "S256")
    ),
    responses(
        (
            status = 302,
            description = "Redirects to iSHARE identity provider for authentication",
            headers(
                ("Location" = String, description = "iSHARE identity provider URL")
            )
        ),
        (
            status = 400,
            description = "Invalid request parameters",
            content_type = "application/json",
            body = ErrorResponse
        )
    )
 )]
async fn get_auth(
    State(app_state): State<AppState>,
    Host(host): Host,
    headers: HeaderMap,
    axum::Extension(db): axum::Extension<sea_orm::DatabaseConnection>,
    Query(query): Query<AuthQuery>,
) -> Result<Redirect, AppError> {
    login_redirect::validate(&query.redirect_uri, &app_state.config.allowed_redirect_uris)
        .ok_or(AppError::InvalidLoginRedirect)?;
    let server_base_url = get_server_base_url(headers, host, &app_state.config.deploy_route)?;
    let state = pkce::begin(db.get_postgres_connection_pool(), query)
        .await?
        .ok_or(AppError::InvalidLoginRedirect)?;

    let redirect_url = app_state
        .satellite_provider
        .handle_h2m_redirect_url_request(&server_base_url, &state)
        .map_err(|err| {
            tracing::error!("error handling h2m redirect request");
            err
        })?;

    return Ok(Redirect::to(&redirect_url));
}

async fn get_auth_params(
    State(app_state): State<AppState>,
    Host(host): Host,
    headers: HeaderMap,
    axum::Extension(db): axum::Extension<sea_orm::DatabaseConnection>,
    Query(query): Query<AuthQuery>,
) -> Result<Json<OAuthRequestForm>, AppError> {
    tracing::info!("handle post auth");

    login_redirect::validate(&query.redirect_uri, &app_state.config.allowed_redirect_uris)
        .ok_or(AppError::InvalidLoginRedirect)?;
    let server_base_url = get_server_base_url(headers, host, &app_state.config.deploy_route)?;
    let state = pkce::begin(db.get_postgres_connection_pool(), query)
        .await?
        .ok_or(AppError::InvalidLoginRedirect)?;

    let oauth_form = app_state
        .satellite_provider
        .get_h2m_redirect_form(&server_base_url, &state)
        .await
        .map_err(|err| {
            tracing::error!("error handling h2m redirect request");
            err
        })?;

    return Ok(axum::Json(oauth_form));
}

async fn post_auth(State(app_state): State<AppState>) -> Result<Redirect, AppError> {
    tracing::info!("handle post auth");

    let redirect_url = app_state.satellite_provider.get_h2m_redirect_base_url();

    return Ok(Redirect::temporary(&redirect_url));
}

#[derive(Deserialize)]
struct LogoutQuery {
    redirect_uri: String,
}

async fn get_logout(
    State(app_state): State<AppState>,
    Query(query): Query<LogoutQuery>,
) -> Result<Redirect, AppError> {
    let redirect_url = app_state
        .satellite_provider
        .get_h2m_logout_url(&query.redirect_uri)?;

    Ok(Redirect::temporary(&redirect_url))
}

#[derive(Deserialize)]
struct AuthCallbackQuery {
    code: String,
    state: String,
}

/// OAuth2 callback endpoint to exchange auth code for token.
#[utoipa::path(
    get,
    path = "/connect/human/auth/code",
    tag = "Authentication",
    params(
        ("code" = String, Query, description = "Authorization code from iSHARE identity provider"),
        ("state" = String, Query, description = "State parameter from initial auth request")
    ),
    responses(
        (
            status = 302,
            description = "Redirects back to original redirect_uri with a one-time code",
            headers(
                ("Location" = String, description = "Original redirect_uri with a one-time code appended")
            )
        ),
        (
            status = 400,
            description = "Invalid callback parameters",
            content_type = "application/json",
            body = ErrorResponse
        ),
        (
            status = 401,
            description = "Authorization code validation failed",
            content_type = "application/json",
            body = ErrorResponse
        )
    )
 )]
async fn get_auth_callback(
    State(state): State<AppState>,
    Host(host): Host,
    headers: HeaderMap,
    axum::Extension(db): axum::Extension<sea_orm::DatabaseConnection>,
    query: Query<AuthCallbackQuery>,
) -> Result<Redirect, AppError> {
    tracing::info!("Handle auth callback");

    let auth_query = pkce::resume(db.get_postgres_connection_pool(), &query.state)
        .await?
        .ok_or(AppError::InvalidLoginRedirect)?;
    let mut redirect_url = login_redirect::validate(
        &auth_query.redirect_uri,
        &state.config.allowed_redirect_uris,
    )
    .ok_or(AppError::InvalidLoginRedirect)?;
    let server_base_url = get_server_base_url(headers, host, &state.config.deploy_route)?;

    let (company_id, user_option) = state
        .satellite_provider
        .handle_h2m_auth_callback(&server_base_url, &query.code)
        .await
        .map_err(|err| {
            tracing::error!("error handling h2m auth callback");
            err
        })?;

    let client_state = auth_query.state.clone();
    let code = pkce::issue(
        db.get_postgres_connection_pool(),
        auth_query,
        &(company_id, user_option),
    )
    .await?;
    redirect_url
        .query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("state", &client_state);
    Ok(Redirect::to(redirect_url.as_str()))
}

#[derive(Serialize, Debug, ToSchema)]
struct TokenResponse {
    access_token: String,
    token_type: String,
    expires_in: u64,
}

#[derive(Deserialize, Debug, ToSchema)]
struct TokenRequest {
    grant_type: String,
    client_assertion_type: String,
    client_id: String,
    client_assertion: String,
    scope: String,
}

/// M2M authentication endpoint to obtain access token
#[utoipa::path(
    post,
    path = "/connect/machine/token",
    tag = "Authentication",
    request_body(
        content_type = "application/x-www-form-urlencoded",
        content = TokenRequest,
        description = "OAuth2 client credentials request with iSHARE assertions"
    ),
    responses(
        (
            status = 200,
            description = "Successfully authenticated, returns JWT access token",
            content_type = "application/json",
            body = TokenResponse
        ),
        (
            status = 400,
            description = "Invalid request parameters",
            content_type = "application/json",
            body = ErrorResponse
        ),
        (
            status = 401,
            description = "Authentication failed - invalid client credentials",
            content_type = "application/json", 
            body = ErrorResponse
        )
    )
 )]
#[axum_macros::debug_handler]
async fn get_machine_token(
    State(state): State<AppState>,
    body: WithRejection<Form<TokenRequest>, AppError>,
) -> Result<Json<TokenResponse>, AppError> {
    let company_id = state
        .satellite_provider
        .handle_m2m_authentication(
            state.time_provider.now(),
            &body.client_id,
            &body.grant_type,
            &body.client_assertion,
            &body.client_assertion_type,
            &body.scope,
            state.config.validate_m2m_certificate,
        )
        .await?;

    let service_access_token = state.server_token.create_token(company_id, None)?;

    Ok(Json(TokenResponse {
        access_token: service_access_token,
        expires_in: state.server_token.jwt_expiry_seconds,
        token_type: "Bearer".to_owned(),
    }))
}

#[derive(serde::Deserialize, utoipa::ToSchema)]
pub struct CodeExchange {
    code: String,
    code_verifier: String,
    redirect_uri: String,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct LoginToken {
    access_token: String,
    token_type: String,
}

#[utoipa::path(
    post,
    path = "/connect/human/exchange",
    request_body = inline(CodeExchange),
    responses(
        (status = 200, description = "Redeemed single-use login code", body = inline(LoginToken)),
        (status = 400, description = "Invalid or expired code, callback or verifier")
    )
)]
async fn exchange_login(
    State(server_token): State<Arc<ServerToken>>,
    axum::Extension(db): axum::Extension<sea_orm::DatabaseConnection>,
    axum::Json(request): axum::Json<CodeExchange>,
) -> Result<axum::response::Response, AppError> {
    use axum::response::IntoResponse;
    let headers = [(axum::http::header::CACHE_CONTROL, "no-store")];
    let Some(identity) = pkce::redeem::<(String, crate::services::server_token::UserOption)>(
        db.get_postgres_connection_pool(),
        &request.code,
        &request.code_verifier,
        &request.redirect_uri,
    )
    .await?
    else {
        return Ok((
            axum::http::StatusCode::BAD_REQUEST,
            headers,
            "invalid_grant",
        )
            .into_response());
    };
    let (company_id, user) = identity;
    let access_token = server_token.create_token(company_id, Some(user))?;
    Ok((
        headers,
        axum::Json(LoginToken {
            access_token,
            token_type: "Bearer".into(),
        }),
    )
        .into_response())
}
