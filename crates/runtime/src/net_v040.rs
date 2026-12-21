use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Serves a single HTTP/1.1 request on `addr`, replying with `status` and `body`.
/// Returns the first request line (e.g. `"GET /health HTTP/1.1"`).
pub fn http_serve_once_impl(addr: &str, status: i64, body: &str) -> Result<String, String> {
    let listener = TcpListener::bind(addr).map_err(|e| format!("bind failed: {}", e))?;
    let (mut stream, _) = listener.accept().map_err(|e| format!("accept failed: {}", e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut request_line = String::new();
    reader
        .read_line(&mut request_line)
        .map_err(|e| format!("read request failed: {}", e))?;

    // Drain headers until blank line
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).unwrap_or(0);
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }

    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let resp = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        status,
        reason,
        body.len(),
        body
    );
    stream
        .write_all(resp.as_bytes())
        .map_err(|e| format!("write response failed: {}", e))?;
    let _ = stream.flush();
    Ok(request_line.trim().to_string())
}

/// Computes RFC 6455 `Sec-WebSocket-Accept` from `Sec-WebSocket-Key` (pure-Rust SHA-1 + Base64).
pub fn ws_handshake_impl(client_key: &str) -> String {
    let mut input = client_key.trim().to_string();
    input.push_str("258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let digest = sha1(input.as_bytes());
    base64_encode(&digest)
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, item) in w.iter_mut().enumerate().take(16) {
            let j = i * 4;
            *item = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

static REDIS_NEXT_ID: AtomicI64 = AtomicI64::new(1);
static REDIS_CONNS: OnceLock<Mutex<HashMap<i64, TcpStream>>> = OnceLock::new();

fn redis_conns() -> &'static Mutex<HashMap<i64, TcpStream>> {
    REDIS_CONNS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Connects to a Redis (RESP2) TCP server and returns a connection handle.
pub fn redis_connect_impl(addr: &str) -> Result<i64, String> {
    let stream = TcpStream::connect(addr).map_err(|e| format!("redis connect failed: {}", e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let id = REDIS_NEXT_ID.fetch_add(1, Ordering::Relaxed);
    redis_conns()
        .lock()
        .map_err(|_| "redis registry lock poisoned".to_string())?
        .insert(id, stream);
    Ok(id)
}

/// Sends a whitespace-tokenized Redis RESP2 command (e.g. `"SET k v"` or `"GET k"`) and reads the reply.
pub fn redis_cmd_impl(conn_id: i64, cmd: &str) -> Result<String, String> {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    if parts.is_empty() {
        return Err("empty redis command".to_string());
    }
    let mut payload = format!("*{}\r\n", parts.len());
    for part in &parts {
        payload.push_str(&format!("${}\r\n{}\r\n", part.len(), part));
    }

    let mut conns = redis_conns()
        .lock()
        .map_err(|_| "redis registry lock poisoned".to_string())?;
    let stream = conns
        .get_mut(&conn_id)
        .ok_or_else(|| format!("unknown redis connection handle {}", conn_id))?;
    stream
        .write_all(payload.as_bytes())
        .map_err(|e| format!("redis write failed: {}", e))?;
    let _ = stream.flush();

    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut header = String::new();
    let n = reader
        .read_line(&mut header)
        .map_err(|e| format!("redis read failed: {}", e))?;
    if n == 0 {
        return Err("redis server closed connection".to_string());
    }
    let trimmed = header.trim_end_matches(&['\r', '\n'][..]);
    if let Some(rest) = trimmed.strip_prefix('+') {
        Ok(rest.to_string())
    } else if let Some(rest) = trimmed.strip_prefix(':') {
        Ok(rest.to_string())
    } else if let Some(rest) = trimmed.strip_prefix('-') {
        Err(rest.to_string())
    } else if let Some(len_s) = trimmed.strip_prefix('$') {
        let len: isize = len_s.parse().map_err(|_| format!("invalid bulk length: {}", len_s))?;
        if len < 0 {
            return Ok(String::new());
        }
        let mut buf = vec![0u8; len as usize];
        reader
            .read_exact(&mut buf)
            .map_err(|e| format!("redis bulk read failed: {}", e))?;
        let mut crlf = [0u8; 2];
        let _ = reader.read_exact(&mut crlf);
        Ok(String::from_utf8_lossy(&buf).into_owned())
    } else {
        Ok(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ws_handshake_rfc6455_vector() {
        // Official RFC 6455 section 1.3 test vector
        assert_eq!(
            ws_handshake_impl("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn test_http_serve_once_loopback() {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = probe.local_addr().unwrap().to_string();
        drop(probe);
        let addr_srv = addr.clone();
        let handle = std::thread::spawn(move || http_serve_once_impl(&addr_srv, 200, "pong"));
        std::thread::sleep(Duration::from_millis(50));
        let mut client = TcpStream::connect(&addr).unwrap();
        client
            .write_all(b"GET /ping HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut resp = String::new();
        client.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("HTTP/1.1 200 OK"));
        assert!(resp.ends_with("pong"));
        let req_line = handle.join().unwrap().unwrap();
        assert_eq!(req_line, "GET /ping HTTP/1.1");
    }

    #[test]
    fn test_redis_resp2_mock_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 256];
            let n = s.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.contains("*1\r\n$4\r\nPING\r\n"));
            s.write_all(b"+PONG\r\n").unwrap();
            let n2 = s.read(&mut buf).unwrap();
            let req2 = String::from_utf8_lossy(&buf[..n2]);
            assert!(req2.contains("GET"));
            s.write_all(b"$5\r\nhello\r\n").unwrap();
        });
        let conn = redis_connect_impl(&addr).unwrap();
        assert_eq!(redis_cmd_impl(conn, "PING").unwrap(), "PONG");
        assert_eq!(redis_cmd_impl(conn, "GET foo").unwrap(), "hello");
        server.join().unwrap();
    }
}
