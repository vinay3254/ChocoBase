use std::net::SocketAddr;
use tempfile::NamedTempFile;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use dbengine::auth::{jwt_secret, sign_jwt, SessionClaims};
use dbengine::{HttpServer, SharedDatabase};

async fn send_http_request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    auth_bearer: Option<&str>,
) -> (u16, serde_json::Value) {
    let mut socket = TcpStream::connect(addr).await.unwrap();

    let auth_header = match auth_bearer {
        Some(token) => format!("Authorization: Bearer {token}\r\n"),
        None => String::new(),
    };

    let body_str = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n{auth_header}Content-Length: {}\r\nConnection: close\r\n\r\n{body_str}",
        body_str.len()
    );

    socket.write_all(req.as_bytes()).await.unwrap();
    socket.flush().await.unwrap();

    let mut response_buf = Vec::new();
    socket.read_to_end(&mut response_buf).await.unwrap();

    let s = String::from_utf8_lossy(&response_buf);
    let status_code: u16 = s
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();

    let body_start = s.find("\r\n\r\n").map(|i| i + 4).unwrap_or(s.len());
    let json_body: serde_json::Value =
        serde_json::from_str(&s[body_start..]).unwrap_or(serde_json::Value::Null);

    (status_code, json_body)
}

#[tokio::test]
async fn test_auth_admin_access_control_and_session_invalidation() {
    let tmp = NamedTempFile::new().unwrap();
    let db = SharedDatabase::create(tmp.path()).unwrap();
    let (server, addr) = HttpServer::bind("127.0.0.1:0".parse().unwrap(), db.clone())
        .await
        .unwrap();

    let secret = jwt_secret();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    // 1. Anonymous request to list admin users must be rejected (401)
    let (code, anon_res) = send_http_request(addr, "GET", "/v1/auth/admin/users", None, None).await;
    assert_eq!(code, 401, "anonymous call to admin list must return 401");
    assert!(anon_res["error"].is_string());

    // 2. Sign up an ordinary user "alice@example.com"
    let (code, signup_res) = send_http_request(
        addr,
        "POST",
        "/v1/auth/signup",
        Some(r#"{"username": "alice@example.com", "password": "Password123!"}"#),
        None,
    )
    .await;
    assert_eq!(code, 201, "signup must succeed");
    let alice_token = signup_res["access_token"]
        .as_str()
        .or_else(|| signup_res["token"].as_str())
        .unwrap()
        .to_string();

    // Verify alice's claims has non-admin role ("user")
    let claims = dbengine::auth::verify_jwt(&alice_token, &secret).unwrap();
    assert_eq!(claims.role, "user");
    let alice_id = claims.sub;

    // 3. Alice (ordinary authenticated user) attempts to access admin list -> must be rejected (403 Forbidden)
    let (code, forbidden_res) = send_http_request(
        addr,
        "GET",
        "/v1/auth/admin/users",
        None,
        Some(&alice_token),
    )
    .await;
    assert_eq!(
        code, 403,
        "ordinary authenticated user must not access admin endpoints: got {code} ({forbidden_res})"
    );
    assert_eq!(forbidden_res["error"], "admin credentials required");

    // 4. Alice attempts to delete user -> must be rejected (403 Forbidden)
    let (code, _del_forbidden) = send_http_request(
        addr,
        "DELETE",
        &format!("/v1/auth/admin/users/{alice_id}"),
        None,
        Some(&alice_token),
    )
    .await;
    assert_eq!(
        code, 403,
        "ordinary authenticated user must not delete users via admin endpoint"
    );

    // 5. Admin (service_role) calls admin list -> 200 OK
    let admin_claims = SessionClaims::new(999, "admin@chocobase.internal", "service_role", now + 3600);
    let admin_jwt = sign_jwt(&admin_claims, &secret);

    let (code, admin_list_res) = send_http_request(
        addr,
        "GET",
        "/v1/auth/admin/users",
        None,
        Some(&admin_jwt),
    )
    .await;
    assert_eq!(code, 200);
    let users = admin_list_res["users"].as_array().unwrap();
    assert!(!users.is_empty(), "admin must be able to list users");

    // Check timestamps are null (not fabricated dates)
    let alice_entry = users.iter().find(|u| u["email"] == "alice@example.com").unwrap();
    assert_eq!(alice_entry["created_at"], serde_json::Value::Null);
    assert_eq!(alice_entry["confirmed_at"], serde_json::Value::Null);

    // 6. Admin deletes non-existent user -> 404 Not Found
    let (code, not_found_res) = send_http_request(
        addr,
        "DELETE",
        "/v1/auth/admin/users/999999",
        None,
        Some(&admin_jwt),
    )
    .await;
    assert_eq!(code, 404, "deleting non-existent user should return 404: {not_found_res}");

    // 7. Verify Alice is currently active via /v1/auth/user
    let (code, user_res) = send_http_request(addr, "GET", "/v1/auth/user", None, Some(&alice_token)).await;
    assert_eq!(code, 200);
    assert_eq!(user_res["email"], "alice@example.com");

    // 8. Admin deletes Alice -> 200 OK
    let (code, del_res) = send_http_request(
        addr,
        "DELETE",
        &format!("/v1/auth/admin/users/{alice_id}"),
        None,
        Some(&admin_jwt),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(del_res["deleted"], 1);

    // 9. Alice's session token is now invalid because the user no longer exists in _users
    let (code, post_del_res) = send_http_request(addr, "GET", "/v1/auth/user", None, Some(&alice_token)).await;
    assert_eq!(
        code, 401,
        "token of deleted user must return 401 Unauthorized: {post_del_res}"
    );

    server.shutdown();
}
