use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::{header, request::Parts, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{config::NodeRole, state::AppState};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone)]
pub struct AuthContext {
    pub role: NodeRole,
    pub tenant_id: String,
    #[allow(dead_code)]
    pub is_loopback_agent: bool,
}

impl AuthContext {
    pub fn is_super_admin(&self) -> bool {
        self.role == NodeRole::SuperAdmin
    }

    pub fn is_admin_or_above(&self) -> bool {
        matches!(self.role, NodeRole::SuperAdmin | NodeRole::Admin)
    }

    pub fn can_access_tenant(&self, owner_tenant: &str) -> bool {
        self.is_super_admin() || owner_tenant == self.tenant_id
    }
}

pub struct AuthRejection {
    status: StatusCode,
    msg: String,
}

impl IntoResponse for AuthRejection {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({ "ok": false, "error": self.msg })),
        )
            .into_response()
    }
}

pub fn has_proxy_headers(headers: &HeaderMap) -> bool {
    const PROXY_HEADERS: [&str; 5] = [
        "x-forwarded-for",
        "x-real-ip",
        "cf-connecting-ip",
        "forwarded",
        "x-forwarded-host",
    ];
    PROXY_HEADERS.iter().any(|h| headers.contains_key(*h))
}

pub fn has_wuyuan_tinyauth_user(headers: &HeaderMap) -> Option<String> {
    ["remote-user", "x-tinyauth-user", "x-forwarded-user"]
        .iter()
        .find_map(|h| headers.get(*h).and_then(|v| v.to_str().ok()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
}

pub async fn resolve_optional_auth(
    _peer_is_loopback: bool,
    _headers: &HeaderMap,
    state: &AppState,
) -> Option<AuthContext> {
    // Edge authentication is delegated to WuYuan Gateway (commons policy protected + Tinyauth).
    Some(AuthContext {
        role: state.config.role,
        tenant_id: "default".to_string(),
        is_loopback_agent: true,
    })
}

impl FromRequestParts<AppState> for AuthContext {
    type Rejection = AuthRejection;

    async fn from_request_parts(
        _parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(AuthContext {
            role: state.config.role,
            tenant_id: "default".to_string(),
            is_loopback_agent: true,
        })
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn hmac_sign_hex(secret: &str, payload: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
    mac.update(payload.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn hmac_verify_hex(secret: &str, payload: &str, signature_hex: &str) -> bool {
    let Ok(sig_bytes) = hex::decode(signature_hex) else {
        return false;
    };
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
    mac.update(payload.as_bytes());
    mac.verify_slice(&sig_bytes).is_ok()
}

pub fn verify_ed25519_b64(pubkey_b64: &str, message: &[u8], sig_b64: &str) -> bool {
    let Ok(pub_bytes) = base64::engine::general_purpose::STANDARD.decode(pubkey_b64.trim()) else {
        return false;
    };
    let Ok(sig_bytes) = base64::engine::general_purpose::STANDARD.decode(sig_b64.trim()) else {
        return false;
    };
    let Ok(pub_arr): Result<[u8; 32], _> = pub_bytes.try_into() else {
        return false;
    };
    let Ok(sig_arr): Result<[u8; 64], _> = sig_bytes.try_into() else {
        return false;
    };
    let Ok(vk) = VerifyingKey::from_bytes(&pub_arr) else {
        return false;
    };
    let sig = Signature::from_bytes(&sig_arr);
    vk.verify(message, &sig).is_ok()
}
