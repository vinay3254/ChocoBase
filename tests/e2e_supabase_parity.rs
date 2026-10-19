use std::net::SocketAddr;
use tempfile::NamedTempFile;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use dbengine::engine::SharedDatabase;
use dbengine::http::websocket::decode_frame;
use dbengine::http::HttpServer;

async fn send_raw_http_bytes(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> (u16, Vec<u8>, serde_json::Value) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let body_bytes = body.unwrap_or(b"");
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\nConnection: close\r\n", body_bytes.len());
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");

    stream.write_all(req.as_bytes()).await.unwrap();
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).await.unwrap();
    }
    stream.flush().await.unwrap();

    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();

    let header_end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(buf.len());
    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let status_code: u16 = header_str
        .lines()
        .next()
        .unwrap_or("HTTP/1.1 500 Internal Server Error")
        .split_whitespace()
        .nth(1)
        .unwrap_or("500")
        .parse()
        .unwrap_or(500);

    let raw_body = if header_end + 4 <= buf.len() {
        buf[header_end + 4..].to_vec()
    } else {
        Vec::new()
    };
    let json_body: serde_json::Value =
        serde_json::from_slice(&raw_body).unwrap_or(serde_json::Value::Null);

    (status_code, raw_body, json_body)
}

async fn send_raw_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (u16, String, serde_json::Value) {
    let body_bytes = body.map(|s| s.as_bytes());
    let (status, raw_bytes, json) = send_raw_http_bytes(addr, method, path, headers, body_bytes).await;
    (status, String::from_utf8_lossy(&raw_bytes).to_string(), json)
}

fn encode_client_masked_text_frame(text: &str) -> Vec<u8> {
    let payload = text.as_bytes();
    let mut frame = Vec::new();
    frame.push(0x81); // FIN + Text
    if payload.len() < 126 {
        frame.push(0x80 | (payload.len() as u8));
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    let mask = [0x33, 0x44, 0x55, 0x66];
    frame.extend_from_slice(&mask);
    for (i, b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    frame
}

#[tokio::test]
async fn test_full_supabase_parity_lifecycle() {
    let tmp = NamedTempFile::new().unwrap();
    let db_path = tmp.path().to_path_buf();
    let db = SharedDatabase::create(&db_path).unwrap();

    let (server, addr) = HttpServer::bind("127.0.0.1:0".parse().unwrap(), db.clone())
        .await
        .unwrap();

    let admin_token = "Bearer test-service-key";
    std::env::set_var("CHOCOBASE_SERVICE_ROLE_KEY", "test-service-key");
    std::env::set_var("CHOCOBASE_TRUSTED_LOCAL_FUNCTIONS", "true");

    // 1. Signup Alice
    let (code, _, alice_signup) = send_raw_http(
        addr,
        "POST",
        "/auth/v1/signup",
        &[("Content-Type", "application/json")],
        Some(&serde_json::json!({
            "email": "alice@supabase.test",
            "password": "Password123!",
            "role": "authenticated"
        }).to_string()),
    ).await;
    assert_eq!(code, 201, "Alice signup failed: {:?}", alice_signup);
    let alice_token = alice_signup["access_token"].as_str().expect("alice token");
    let alice_refresh = alice_signup["refresh_token"].as_str().expect("alice refresh token");
    let alice_bearer = format!("Bearer {alice_token}");

    // Inspect Alice user profile
    let (code, _, alice_user) = send_raw_http(
        addr,
        "GET",
        "/auth/v1/user",
        &[("Authorization", &alice_bearer)],
        None,
    ).await;
    assert_eq!(code, 200);
    let alice_id = if let Some(s) = alice_user["id"].as_str() {
        s.to_string()
    } else {
        alice_user["id"].to_string()
    };

    // 2. Signup Bob
    let (code, _, bob_signup) = send_raw_http(
        addr,
        "POST",
        "/auth/v1/signup",
        &[("Content-Type", "application/json")],
        Some(&serde_json::json!({
            "email": "bob@supabase.test",
            "password": "Password123!",
            "role": "authenticated"
        }).to_string()),
    ).await;
    assert_eq!(code, 201);
    let bob_token = bob_signup["access_token"].as_str().expect("bob token");
    let bob_bearer = format!("Bearer {bob_token}");

    // 3. Alice creates a private storage bucket
    let (code, _, _) = send_raw_http(
        addr,
        "POST",
        "/storage/v1/bucket",
        &[
            ("Authorization", &alice_bearer),
            ("Content-Type", "application/json"),
        ],
        Some(&serde_json::json!({
            "id": "alice-vault",
            "name": "alice-vault",
            "public": false
        }).to_string()),
    ).await;
    assert_eq!(code, 201);

    // 4. Alice uploads private object 'avatar.png' with arbitrary binary payload (including 0x00, 0xFF, invalid UTF-8)
    let binary_payload: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0xFF, 0xFE, 0x00, 0xCA, 0xFE, 0xBA, 0xBE];
    let (code, _, _) = send_raw_http_bytes(
        addr,
        "POST",
        "/storage/v1/object/alice-vault/avatar.png",
        &[
            ("Authorization", &alice_bearer),
            ("Content-Type", "image/png"),
        ],
        Some(binary_payload),
    ).await;
    assert_eq!(code, 200);

    // 5. Alice downloads her own private object -> 200 OK and matching binary bytes
    let (code, raw_bytes, _) = send_raw_http_bytes(
        addr,
        "GET",
        "/storage/v1/object/authenticated/alice-vault/avatar.png",
        &[("Authorization", &alice_bearer)],
        None,
    ).await;
    assert_eq!(code, 200);
    assert_eq!(raw_bytes, binary_payload, "Downloaded bytes must match uploaded arbitrary binary bytes exactly");

    // 6. Bob attempts to download Alice's private object -> 403 Forbidden!
    let (code, _, _) = send_raw_http(
        addr,
        "GET",
        "/storage/v1/object/authenticated/alice-vault/avatar.png",
        &[("Authorization", &bob_bearer)],
        None,
    ).await;
    assert_eq!(code, 403, "Bob must be forbidden from downloading Alice's private object");

    // 7. Bob attempts to render Alice's private image -> 403 Forbidden!
    let (code, _, _) = send_raw_http(
        addr,
        "GET",
        "/storage/v1/render/image/authenticated/alice-vault/avatar.png",
        &[("Authorization", &bob_bearer)],
        None,
    ).await;
    assert_eq!(code, 403, "Bob must be forbidden from rendering Alice's private image");

    // Anonymous also blocked -> 401 Unauthorized
    let (code, _, _) = send_raw_http(
        addr,
        "GET",
        "/storage/v1/object/public/alice-vault/avatar.png",
        &[],
        None,
    ).await;
    assert_eq!(code, 401);

    // 8. Alice signs URL for 60 seconds
    let (code, _, sign_res) = send_raw_http(
        addr,
        "POST",
        "/storage/v1/object/sign/alice-vault/avatar.png",
        &[
            ("Authorization", &alice_bearer),
            ("Content-Type", "application/json"),
        ],
        Some(&serde_json::json!({ "expiresIn": 60 }).to_string()),
    ).await;
    assert_eq!(code, 200);
    let signed_url = sign_res["signedURL"].as_str().expect("signed URL");

    // Anyone with valid signed URL downloads successfully and gets exact binary payload
    let (code, signed_download, _) = send_raw_http_bytes(addr, "GET", signed_url, &[], None).await;
    assert_eq!(code, 200);
    assert_eq!(signed_download, binary_payload, "Signed URL download must match uploaded binary bytes exactly");

    // 9. Admin deletes Alice's user
    let (code, _, _) = send_raw_http(
        addr,
        "DELETE",
        &format!("/v1/auth/admin/users/{alice_id}"),
        &[("Authorization", admin_token)],
        None,
    ).await;
    assert_eq!(code, 200);

    // 10. Alice's old JWT is immediately revoked across storage and user endpoints
    let (code, _, _) = send_raw_http(
        addr,
        "GET",
        "/auth/v1/user",
        &[("Authorization", &alice_bearer)],
        None,
    ).await;
    assert_eq!(code, 401, "Deleted user's JWT must be rejected on /auth/v1/user");

    let (code, _, _) = send_raw_http(
        addr,
        "GET",
        "/storage/v1/object/authenticated/alice-vault/avatar.png",
        &[("Authorization", &alice_bearer)],
        None,
    ).await;
    assert_eq!(code, 401, "Deleted user's JWT must be rejected on storage download");

    let (code, _, _) = send_raw_http(
        addr,
        "POST",
        "/auth/v1/token?grant_type=refresh_token",
        &[("Content-Type", "application/json")],
        Some(&serde_json::json!({ "refresh_token": alice_refresh }).to_string()),
    ).await;
    assert!(code == 400 || code == 401, "Revoked user refresh token must be rejected");

    // 11. WebSocket Broadcast Delivery: Client A (Bob) to Client B
    let mut ws_client_a = TcpStream::connect(addr).await.unwrap();
    let ws_key_a = "dGhlIHNhbXBsZSBub25jZQ==";
    let handshake_a = format!(
        "GET /v1/realtime/v1/websocket?apikey={bob_token}&vsn=1.0.0 HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key_a}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    ws_client_a.write_all(handshake_a.as_bytes()).await.unwrap();
    let mut buf = [0u8; 1024];
    let n = ws_client_a.read(&mut buf).await.unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).contains("101 Switching Protocols"));

    let mut ws_client_b = TcpStream::connect(addr).await.unwrap();
    let ws_key_b = "c2Vjb25kIG5vbmNlIGZvciBi";
    let handshake_b = format!(
        "GET /v1/realtime/v1/websocket?apikey=test-service-key&vsn=1.0.0 HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key_b}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    ws_client_b.write_all(handshake_b.as_bytes()).await.unwrap();
    let n = ws_client_b.read(&mut buf).await.unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).contains("101 Switching Protocols"));

    // Both join channel room:shared
    let join_msg = serde_json::json!({
        "topic": "room:shared",
        "event": "phx_join",
        "payload": {},
        "ref": "1"
    }).to_string();
    ws_client_a.write_all(&encode_client_masked_text_frame(&join_msg)).await.unwrap();
    ws_client_b.write_all(&encode_client_masked_text_frame(&join_msg)).await.unwrap();

    // Read join replies
    let _ = ws_client_a.read(&mut buf).await.unwrap();
    let _ = ws_client_b.read(&mut buf).await.unwrap();

    // Client A broadcasts message
    let bcast_msg = serde_json::json!({
        "topic": "room:shared",
        "event": "broadcast",
        "payload": { "text": "Supabase Parity Broadcast Verified" },
        "ref": "2"
    }).to_string();
    ws_client_a.write_all(&encode_client_masked_text_frame(&bcast_msg)).await.unwrap();

    // Client B receives Client A's broadcast
    let n = ws_client_b.read(&mut buf).await.unwrap();
    let (_, payload, _) = decode_frame(&buf[..n]).expect("decode frame for client B");
    let received: serde_json::Value = serde_json::from_slice(&payload).expect("valid json");
    assert_eq!(received["topic"], "room:shared");
    assert_eq!(received["event"], "broadcast");
    assert_eq!(received["payload"]["text"], "Supabase Parity Broadcast Verified");

    // 12. Deploy real serverless function and verify real execution
    let (code, _, deploy_res) = send_raw_http(
        addr,
        "POST",
        "/v1/functions/v1/deploy",
        &[
            ("Authorization", admin_token),
            ("Content-Type", "application/json"),
        ],
        Some(&serde_json::json!({
            "name": "evaluator",
            "runtime": "node",
            "script": "const payload = JSON.parse(process.env.CHOCOBASE_FUNCTION_PAYLOAD || '{}'); console.log(JSON.stringify({ result: (payload.a || 0) + (payload.b || 0) }));"
        }).to_string()),
    ).await;
    assert_eq!(code, 201, "Function deploy failed: {:?}", deploy_res);

    let (code, _, fn_res) = send_raw_http(
        addr,
        "POST",
        "/functions/v1/evaluator",
        &[("Content-Type", "application/json")],
        Some(&serde_json::json!({ "a": 15, "b": 27 }).to_string()),
    ).await;
    assert_eq!(code, 200, "Function invoke failed: {:?}", fn_res);
    assert_eq!(fn_res["result"], 42);

    // 13. Verify function persistence across DB reload / server restart
    drop(server);
    let db2 = SharedDatabase::open(&db_path).unwrap();
    let (server2, addr2) = HttpServer::bind("127.0.0.1:0".parse().unwrap(), db2)
        .await
        .unwrap();

    let (code, _, fn_res2) = send_raw_http(
        addr2,
        "POST",
        "/functions/v1/evaluator",
        &[("Content-Type", "application/json")],
        Some(&serde_json::json!({ "a": 100, "b": 200 }).to_string()),
    ).await;
    assert_eq!(code, 200, "Function failed after DB reload: {:?}", fn_res2);
    assert_eq!(fn_res2["result"], 300);

    // Verify deleted Alice remains revoked across server restart / database reopen
    let (code, _, _) = send_raw_http(
        addr2,
        "GET",
        "/auth/v1/user",
        &[("Authorization", &alice_bearer)],
        None,
    ).await;
    assert_eq!(code, 401, "Deleted Alice must remain revoked across separate server restart");

    // 14. Dynamic auth.uid() RLS Isolation on User Tables
    let (code, _, _) = send_raw_http(
        addr2,
        "POST",
        "/v1/sql",
        &[
            ("Authorization", admin_token),
            ("Content-Type", "application/json"),
        ],
        Some(&serde_json::json!({
            "sql": "CREATE TABLE user_notes (id INTEGER PRIMARY KEY, owner_id INTEGER, title TEXT);"
        }).to_string()),
    ).await;
    assert_eq!(code, 200);

    let (code, _, _) = send_raw_http(
        addr2,
        "POST",
        "/v1/sql",
        &[
            ("Authorization", admin_token),
            ("Content-Type", "application/json"),
        ],
        Some(&serde_json::json!({
            "sql": "ALTER TABLE user_notes ENABLE ROW LEVEL SECURITY;"
        }).to_string()),
    ).await;
    assert_eq!(code, 200);

    let (code, _, _) = send_raw_http(
        addr2,
        "POST",
        "/v1/sql",
        &[
            ("Authorization", admin_token),
            ("Content-Type", "application/json"),
        ],
        Some(&serde_json::json!({
            "sql": "CREATE POLICY select_own ON user_notes FOR SELECT USING (owner_id = auth.uid());"
        }).to_string()),
    ).await;
    assert_eq!(code, 200);

    // Signup Charlie to get a third distinct user account
    let (code, _, charlie_signup) = send_raw_http(
        addr2,
        "POST",
        "/auth/v1/signup",
        &[("Content-Type", "application/json")],
        Some(&serde_json::json!({
            "email": "charlie@supabase.test",
            "password": "Password123!",
            "role": "authenticated"
        }).to_string()),
    ).await;
    assert_eq!(code, 201);
    let charlie_token = charlie_signup["access_token"].as_str().expect("charlie token");
    let charlie_bearer = format!("Bearer {charlie_token}");

    // Inspect user IDs for Bob and Charlie
    let (code, _, bob_user) = send_raw_http(
        addr2,
        "GET",
        "/auth/v1/user",
        &[("Authorization", &bob_bearer)],
        None,
    ).await;
    assert_eq!(code, 200);
    let bob_id = bob_user["id"].to_string().replace('"', "");

    let (code, _, charlie_user) = send_raw_http(
        addr2,
        "GET",
        "/auth/v1/user",
        &[("Authorization", &charlie_bearer)],
        None,
    ).await;
    assert_eq!(code, 200);
    let charlie_id = charlie_user["id"].to_string().replace('"', "");

    // Insert notes owned by bob_id and charlie_id
    let insert_sql = format!(
        "INSERT INTO user_notes (id, owner_id, title) VALUES (1, {bob_id}, 'Bob personal note'), (2, {charlie_id}, 'Charlie personal note');"
    );
    let (code, _, _) = send_raw_http(
        addr2,
        "POST",
        "/v1/sql",
        &[
            ("Authorization", admin_token),
            ("Content-Type", "application/json"),
        ],
        Some(&serde_json::json!({ "sql": insert_sql }).to_string()),
    ).await;
    assert_eq!(code, 200);

    // Bob queries under his JWT context: auth.uid() == bob_id
    let (code, _, bob_notes_res) = send_raw_http(
        addr2,
        "GET",
        "/rest/v1/user_notes",
        &[("Authorization", &bob_bearer)],
        None,
    ).await;
    assert_eq!(code, 200);
    let bob_notes = bob_notes_res.as_array().expect("array of notes");
    assert_eq!(bob_notes.len(), 1, "Bob must only see his own note under dynamic auth.uid()");
    assert_eq!(bob_notes[0]["title"], "Bob personal note");

    // Charlie queries under his JWT context: auth.uid() == charlie_id
    let (code, _, charlie_notes_res) = send_raw_http(
        addr2,
        "GET",
        "/rest/v1/user_notes",
        &[("Authorization", &charlie_bearer)],
        None,
    ).await;
    assert_eq!(code, 200);
    let charlie_notes = charlie_notes_res.as_array().expect("array of notes");
    assert_eq!(charlie_notes.len(), 1, "Charlie must only see his own note under dynamic auth.uid()");
    assert_eq!(charlie_notes[0]["title"], "Charlie personal note");

    // Anonymous query -> 0 notes returned
    let (code, _, anon_notes_res) = send_raw_http(
        addr2,
        "GET",
        "/rest/v1/user_notes",
        &[],
        None,
    ).await;
    assert_eq!(code, 200);
    let anon_notes = anon_notes_res.as_array().expect("array of notes");
    assert_eq!(anon_notes.len(), 0, "Anonymous must see 0 notes under auth.uid() RLS policy");

    // 17. Auth Fail-Closed Security Checks: Wrong password & nonexistent user
    let (code, _, _) = send_raw_http(
        addr2,
        "POST",
        "/auth/v1/token?grant_type=password",
        &[("Content-Type", "application/json")],
        Some(&serde_json::json!({
            "email": "bob@supabase.test",
            "password": "WrongPassword!"
        }).to_string()),
    ).await;
    assert_eq!(code, 401, "Wrong password must return HTTP 401");

    let (code, _, _) = send_raw_http(
        addr2,
        "POST",
        "/auth/v1/token?grant_type=password",
        &[("Content-Type", "application/json")],
        Some(&serde_json::json!({
            "email": "nonexistent@supabase.test",
            "password": "Password123!"
        }).to_string()),
    ).await;
    assert_eq!(code, 401, "Nonexistent user must return HTTP 401");

    // 18. User Logout immediately revokes token
    let (code, _, _) = send_raw_http(
        addr2,
        "POST",
        "/auth/v1/logout",
        &[("Authorization", &bob_bearer)],
        None,
    ).await;
    assert_eq!(code, 200);

    let (code, _, _) = send_raw_http(
        addr2,
        "GET",
        "/auth/v1/user",
        &[("Authorization", &bob_bearer)],
        None,
    ).await;
    assert_eq!(code, 401, "Logged out user JWT must immediately return 401");

    // 19. Deploy and invoke edge function with environment secrets
    let (code, _, _) = send_raw_http(
        addr2,
        "POST",
        "/v1/functions/v1/deploy",
        &[
            ("Authorization", admin_token),
            ("Content-Type", "application/json"),
        ],
        Some(&serde_json::json!({
            "name": "calc_tax",
            "runtime": "node",
            "script": "const payload = JSON.parse(process.env.CHOCOBASE_FUNCTION_PAYLOAD || '{}'); const rate = parseFloat(process.env.TAX_RATE || '0.2'); console.log(JSON.stringify({ amount: payload.amount, tax: payload.amount * rate }));",
            "verify_jwt": false,
            "timeout_ms": 3000,
            "env": {
                "TAX_RATE": "0.15"
            }
        }).to_string()),
    ).await;
    assert_eq!(code, 201);

    let (code, _, fn_res) = send_raw_http(
        addr2,
        "POST",
        "/functions/v1/calc_tax",
        &[("Content-Type", "application/json")],
        Some(&serde_json::json!({
            "amount": 200
        }).to_string()),
    ).await;
    assert_eq!(code, 200);
    assert_eq!(fn_res["amount"], 200);
    assert_eq!(fn_res["tax"], 30.0);

    server2.shutdown();
}
