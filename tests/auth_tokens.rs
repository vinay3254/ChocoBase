use std::net::SocketAddr;
use tempfile::NamedTempFile;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use dbengine::auth::{
    issue_refresh_token, rotate_active_key, rotate_refresh_token, sign_jwt, verify_jwt,
    SessionClaims, DEFAULT_DEV_JWT_SECRET,
};
use dbengine::{HttpServer, SharedDatabase};

async fn send_http_post(addr: SocketAddr, path: &str, body: &str) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );

    stream.write_all(req.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();

    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();

    let resp_str = String::from_utf8_lossy(&buf);
    let status_code: u16 = resp_str
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();

    let body_idx = resp_str.find("\r\n\r\n").unwrap() + 4;
    let json_body: serde_json::Value =
        serde_json::from_str(&resp_str[body_idx..]).unwrap_or(serde_json::Value::Null);

    (status_code, json_body)
}

#[test]
fn test_rfc7519_jwt_validation_and_security_checks() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    // 1. Valid token
    let valid_claims = SessionClaims::new(42, "tester", "user", now + 3600);
    let token = sign_jwt(&valid_claims, DEFAULT_DEV_JWT_SECRET);
    let verified = verify_jwt(&token, DEFAULT_DEV_JWT_SECRET).unwrap();
    assert_eq!(verified.sub, 42);
    assert_eq!(verified.username, "tester");

    // 2. Expired token
    let expired_claims = SessionClaims {
        iss: "chocobase-auth".into(),
        aud: "authenticated".into(),
        sub: 42,
        username: "tester".into(),
        role: "user".into(),
        exp: now - 100,
        iat: now - 200,
        nbf: now - 200,
        jti: None,
    };
    let expired_token = sign_jwt(&expired_claims, DEFAULT_DEV_JWT_SECRET);
    assert!(verify_jwt(&expired_token, DEFAULT_DEV_JWT_SECRET).is_err());

    // 3. nbf in future
    let nbf_future_claims = SessionClaims {
        iss: "chocobase-auth".into(),
        aud: "authenticated".into(),
        sub: 42,
        username: "tester".into(),
        role: "user".into(),
        exp: now + 3600,
        iat: now,
        nbf: now + 1000,
        jti: None,
    };
    let nbf_token = sign_jwt(&nbf_future_claims, DEFAULT_DEV_JWT_SECRET);
    assert!(verify_jwt(&nbf_token, DEFAULT_DEV_JWT_SECRET).is_err());

    // 4. Invalid signature / tampering
    let mut tampered_token = token.clone();
    tampered_token.push_str("tampered");
    assert!(verify_jwt(&tampered_token, DEFAULT_DEV_JWT_SECRET).is_err());

    // 5. Wrong issuer / audience
    let mut bad_iss = valid_claims.clone();
    bad_iss.iss = "evil-issuer".into();
    let bad_iss_token = sign_jwt(&bad_iss, DEFAULT_DEV_JWT_SECRET);
    assert!(verify_jwt(&bad_iss_token, DEFAULT_DEV_JWT_SECRET).is_err());
}

#[test]
fn test_jwt_key_rotation() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    let claims = SessionClaims::new(100, "rotator", "admin", now + 3600);
    let initial_secret = DEFAULT_DEV_JWT_SECRET;
    let old_token = sign_jwt(&claims, initial_secret);

    // Rotate active signing key to k2
    let new_secret = b"chocobase-new-rotated-secret-key-32b!".to_vec();
    rotate_active_key("k2", new_secret.clone());

    // Old token should still be valid because KeyStore retains previous keys
    let verified_old = verify_jwt(&old_token, initial_secret).unwrap();
    assert_eq!(verified_old.sub, 100);

    // Newly signed tokens use the new key k2
    let new_claims = SessionClaims::new(101, "new_user", "user", now + 3600);
    let new_token = sign_jwt(&new_claims, &new_secret);
    let verified_new = verify_jwt(&new_token, &new_secret).unwrap();
    assert_eq!(verified_new.sub, 101);
}

#[test]
fn test_refresh_token_rotation_and_reuse_detection() {
    // 1. Issue initial token
    let (t1, _family) = issue_refresh_token(500, "dev", "user");
    assert!(t1.starts_with("rt_"));

    // 2. Rotate t1 -> get t2
    let (claims2, t2) = rotate_refresh_token(&t1).unwrap();
    assert_eq!(claims2.sub, 500);
    assert_ne!(t1, t2);

    // 3. Rotate t2 -> get t3
    let (claims3, t3) = rotate_refresh_token(&t2).unwrap();
    assert_eq!(claims3.sub, 500);
    assert_ne!(t2, t3);

    // 4. REUSE DETECTION: Attacker tries to replay t1 (already rotated)
    let reuse_err = rotate_refresh_token(&t1);
    assert!(reuse_err.is_err());
    assert!(reuse_err
        .unwrap_err()
        .to_string()
        .contains("reuse detected"));

    // 5. Because family was invalidated, legitimate t3 is now also revoked
    let t3_revoked_err = rotate_refresh_token(&t3);
    assert!(t3_revoked_err.is_err());
}

#[tokio::test]
async fn test_http_auth_refresh_and_logout_endpoints() {
    let file = NamedTempFile::new().unwrap();
    let db = SharedDatabase::create(file.path()).unwrap();
    let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let (_server, bound_addr) = HttpServer::bind(addr, db).await.unwrap();

    // 1. Sign up
    let signup_body = r#"{"username": "grace", "password": "grace_password_123"}"#;
    let (code, signup_res) = send_http_post(bound_addr, "/v1/auth/signup", signup_body).await;
    assert_eq!(code, 201);
    let rt1 = signup_res["refresh_token"].as_str().unwrap().to_string();

    // 2. Refresh token
    let refresh_body = format!(r#"{{"refresh_token": "{rt1}"}}"#);
    let (code, refresh_res) = send_http_post(bound_addr, "/v1/auth/refresh", &refresh_body).await;
    assert_eq!(code, 200);
    let rt2 = refresh_res["refresh_token"].as_str().unwrap().to_string();
    assert_ne!(rt1, rt2);

    // 3. Logout
    let logout_body = format!(r#"{{"refresh_token": "{rt2}"}}"#);
    let (code, logout_res) = send_http_post(bound_addr, "/v1/auth/logout", &logout_body).await;
    assert_eq!(code, 200);
    assert_eq!(logout_res["status"], "logged_out");

    // 4. Refresh after logout fails
    let (code, _) = send_http_post(bound_addr, "/v1/auth/refresh", &logout_body).await;
    assert_eq!(code, 401);
}

async fn send_http_req(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let body_str = body.unwrap_or("");
    let mut headers_str = String::new();
    for (k, v) in headers {
        headers_str.push_str(&format!("{k}: {v}\r\n"));
    }
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{headers_str}Content-Length: {}\r\nConnection: close\r\n\r\n{body_str}",
        body_str.len()
    );

    stream.write_all(req.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();

    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();

    let resp_str = String::from_utf8_lossy(&buf);
    let status_code: u16 = resp_str
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();

    let body_idx = resp_str.find("\r\n\r\n").unwrap() + 4;
    let json_body: serde_json::Value =
        serde_json::from_str(&resp_str[body_idx..]).unwrap_or(serde_json::Value::Null);

    (status_code, json_body)
}

#[tokio::test]
async fn test_logout_fresh_login_token_revocation_restart_and_deletion_regression() {
    let file = NamedTempFile::new().unwrap();
    let db_path = file.path().to_path_buf();
    let db = SharedDatabase::create(&db_path).unwrap();
    let (server, addr) = HttpServer::bind("127.0.0.1:0".parse().unwrap(), db).await.unwrap();

    let admin_secret = "chocobase-service-role-admin";
    std::env::set_var("CHOCOBASE_SERVICE_ROLE_KEY", admin_secret);
    let admin_auth = [("Authorization", "Bearer chocobase-service-role-admin")];

    // 1. Signup user "testuser"
    let signup_body = r#"{"username": "testuser", "password": "secure_password_123"}"#;
    let (code, signup_res) = send_http_req(addr, "POST", "/auth/v1/signup", &[("Content-Type", "application/json")], Some(signup_body)).await;
    assert_eq!(code, 201);
    let user_id = signup_res["user"]["id"].as_i64().unwrap();
    let token_1 = signup_res["access_token"].as_str().unwrap().to_string();
    let rt_1 = signup_res["refresh_token"].as_str().unwrap().to_string();
    let bearer_1 = format!("Bearer {token_1}");

    // 2. GET /auth/v1/user with token_1 -> 200 OK
    let (code, user_res) = send_http_req(addr, "GET", "/auth/v1/user", &[("Authorization", &bearer_1)], None).await;
    assert_eq!(code, 200);
    assert_eq!(user_res["id"], user_id);

    // 3. User logs out with Bearer token_1 and refresh token: POST /auth/v1/logout
    let logout_body = serde_json::json!({ "refresh_token": rt_1 }).to_string();
    let (code, logout_res) = send_http_req(addr, "POST", "/auth/v1/logout", &[("Authorization", &bearer_1), ("Content-Type", "application/json")], Some(&logout_body)).await;
    assert_eq!(code, 200);
    assert_eq!(logout_res["status"], "logged_out");

    // 4. Old token_1 must be rejected -> 401 Unauthorized
    let (code, _) = send_http_req(addr, "GET", "/auth/v1/user", &[("Authorization", &bearer_1)], None).await;
    assert_eq!(code, 401, "Old token must be rejected after logout");

    // 5. Old refresh token rt_1 must be rejected -> 401 Unauthorized
    let refresh_body_1 = serde_json::json!({ "refresh_token": rt_1 }).to_string();
    let (code, _) = send_http_req(addr, "POST", "/auth/v1/token?grant_type=refresh_token", &[("Content-Type", "application/json")], Some(&refresh_body_1)).await;
    assert_eq!(code, 401, "Old refresh token must be rejected after logout");

    // 6. Fresh authenticated login with correct password -> MUST WORK (200 OK)
    // (Previously failed with 401 because subject was banned forever on logout)
    let login_body = serde_json::json!({
        "username": "testuser",
        "password": "secure_password_123"
    }).to_string();
    let (code, login_res) = send_http_req(addr, "POST", "/auth/v1/token?grant_type=password", &[("Content-Type", "application/json")], Some(&login_body)).await;
    assert_eq!(code, 200, "Fresh login after logout must succeed: {:?}", login_res);
    let token_2 = login_res["access_token"].as_str().unwrap().to_string();
    let rt_2 = login_res["refresh_token"].as_str().unwrap().to_string();
    let bearer_2 = format!("Bearer {token_2}");
    assert_ne!(token_1, token_2);
    assert_ne!(rt_1, rt_2);

    // 7. GET /auth/v1/user with newly-issued token_2 -> MUST WORK (200 OK)
    let (code, user_res2) = send_http_req(addr, "GET", "/auth/v1/user", &[("Authorization", &bearer_2)], None).await;
    assert_eq!(code, 200, "Newly-issued token must return 200 for user");
    assert_eq!(user_res2["id"], user_id);

    // 8. Old token_1 still rejected
    let (code, _) = send_http_req(addr, "GET", "/auth/v1/user", &[("Authorization", &bearer_1)], None).await;
    assert_eq!(code, 401, "Old token_1 must not be revalidated on fresh login");

    // 9. Old refresh token rt_1 still rejected
    let (code, _) = send_http_req(addr, "POST", "/auth/v1/token?grant_type=refresh_token", &[("Content-Type", "application/json")], Some(&refresh_body_1)).await;
    assert_eq!(code, 401);

    // 10. New refresh token rt_2 works
    let refresh_body_2 = serde_json::json!({ "refresh_token": rt_2 }).to_string();
    let (code, rotate_res) = send_http_req(addr, "POST", "/auth/v1/token?grant_type=refresh_token", &[("Content-Type", "application/json")], Some(&refresh_body_2)).await;
    assert_eq!(code, 200);
    let token_3 = rotate_res["access_token"].as_str().unwrap().to_string();
    let rt_3 = rotate_res["refresh_token"].as_str().unwrap().to_string();
    let bearer_3 = format!("Bearer {token_3}");

    // 11. SERVER RESTART SIMULATION: drop server, reopen DB, bind new server
    server.shutdown();
    let db2 = SharedDatabase::open(&db_path).unwrap();
    let (server2, addr2) = HttpServer::bind("127.0.0.1:0".parse().unwrap(), db2).await.unwrap();

    // Across restart: old token_1 still 401
    let (code, _) = send_http_req(addr2, "GET", "/auth/v1/user", &[("Authorization", &bearer_1)], None).await;
    assert_eq!(code, 401, "Old token_1 must remain revoked across server restart");

    // Across restart: old refresh token rt_1 still 401
    let (code, _) = send_http_req(addr2, "POST", "/auth/v1/token?grant_type=refresh_token", &[("Content-Type", "application/json")], Some(&refresh_body_1)).await;
    assert_eq!(code, 401, "Old refresh token rt_1 must remain revoked across server restart");

    // Across restart: active token_3 works
    let (code, _) = send_http_req(addr2, "GET", "/auth/v1/user", &[("Authorization", &bearer_3)], None).await;
    assert_eq!(code, 200, "Active token_3 must work across server restart");

    // Across restart: active refresh token rt_3 works
    let refresh_body_3 = serde_json::json!({ "refresh_token": rt_3 }).to_string();
    let (code, rotate_res2) = send_http_req(addr2, "POST", "/auth/v1/token?grant_type=refresh_token", &[("Content-Type", "application/json")], Some(&refresh_body_3)).await;
    assert_eq!(code, 200, "Active refresh token rt_3 must work across server restart");
    let token_4 = rotate_res2["access_token"].as_str().unwrap().to_string();
    let bearer_4 = format!("Bearer {token_4}");

    // 12. Admin deletes user: DELETE /v1/auth/admin/users/:user_id
    let (code, _) = send_http_req(addr2, "DELETE", &format!("/v1/auth/admin/users/{user_id}"), &admin_auth, None).await;
    assert_eq!(code, 200, "User deletion must succeed");

    // 13. Deleted user's token_4 is immediately rejected durably -> 401
    let (code, _) = send_http_req(addr2, "GET", "/auth/v1/user", &[("Authorization", &bearer_4)], None).await;
    assert_eq!(code, 401, "Deleted user's token must be revoked");

    // 14. Fresh login for deleted user fails -> 401
    let (code, _) = send_http_req(addr2, "POST", "/auth/v1/token?grant_type=password", &[("Content-Type", "application/json")], Some(&login_body)).await;
    assert_eq!(code, 401, "Deleted user cannot log in");

    // 15. Server restart after deletion: tokens remain blocked durably
    server2.shutdown();
    let db3 = SharedDatabase::open(&db_path).unwrap();
    let (server3, addr3) = HttpServer::bind("127.0.0.1:0".parse().unwrap(), db3).await.unwrap();

    let (code, _) = send_http_req(addr3, "GET", "/auth/v1/user", &[("Authorization", &bearer_4)], None).await;
    assert_eq!(code, 401, "Deleted user's token must remain permanently blocked across restart");

    server3.shutdown();
}
