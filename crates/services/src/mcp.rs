//! A small local server for an AI assistant (Model Context Protocol over HTTP). Off unless the user turns it on;
//! listens on this computer only, and only answers those who have the key of the moment.
use plan::json::Json;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

pub enum Answer { Text(String), Image(Vec<u8>) }
/// One call of a tool, to be answered by the window.
pub struct Call { pub tool: String, pub args: Json, pub reply: Sender<Result<Answer, String>> }

pub struct Server { pub port: u16, pub key: String, stop: Arc<AtomicBool> }
impl Drop for Server { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); let _ = TcpStream::connect(("127.0.0.1", self.port)); } }

/// Unguessable: the standard library seeds its hashers from the system's random source.
fn new_key() -> String { (0..2).map(|k| { let mut h = std::hash::RandomState::new().build_hasher(); h.write_u32(k); format!("{:016x}", h.finish()) }).collect() }

pub fn start(port: u16, key: Option<String>, tools: Json, ask: impl Fn(Call) + Send + Sync + 'static) -> Result<Server, String> {
    let l = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("Port {port} : {e}"))?;
    let (port, key, stop) = (l.local_addr().map_err(|e| e.to_string())?.port(), key.unwrap_or_else(new_key), Arc::new(AtomicBool::new(false)));
    let shared = Arc::new((key.clone(), tools, ask));
    let halt = stop.clone();
    std::thread::spawn(move || for s in l.incoming() {
        if halt.load(Ordering::Relaxed) { return; }
        let (Ok(s), shared, halt) = (s, shared.clone(), halt.clone()) else { continue };
        std::thread::spawn(move || { let _ = serve(s, &shared.0, &shared.1, &shared.2, &halt); });
    });
    Ok(Server { port, key, stop })
}

fn same(a: &str, b: &str) -> bool { a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |s, (x, y)| s | (x ^ y)) == 0 }

fn serve(s: TcpStream, key: &str, tools: &Json, ask: &impl Fn(Call), halt: &AtomicBool) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(60)))?;
    let mut out = s.try_clone()?;
    let mut input = BufReader::new(s);
    loop {
        let mut head = vec![];
        loop {
            let mut line = String::new();
            if (&mut input).take(8192).read_line(&mut line)? == 0 { return Ok(()); }
            let line = line.trim_end().to_string();
            if line.is_empty() { break; }
            head.push(line);
            if head.len() > 100 { return Ok(()); }
        }
        let header = |n: &str| head.iter().skip(1).find_map(|l| { let (k, v) = l.split_once(':')?; k.eq_ignore_ascii_case(n).then(|| v.trim()) });
        let size: usize = header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
        if size > 4 << 20 { return Ok(()); }
        let mut body = vec![0; size];
        input.read_exact(&mut body)?;
        let mut send = |status: &str, text: &str| write!(out, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{text}", text.len());
        // A web page open in a browser must not be able to talk to the application.
        let local = header("host").is_some_and(|h| { let h = h.rsplit_once(':').map_or(h, |x| x.0); h == "127.0.0.1" || h == "localhost" });
        if header("origin").is_some() || !local { send("403 Forbidden", "")?; return Ok(()); }
        if !header("authorization").and_then(|a| a.strip_prefix("Bearer ")).is_some_and(|k| same(k, key)) || halt.load(Ordering::Relaxed) { send("401 Unauthorized", "")?; return Ok(()); }
        if !head.first().is_some_and(|l| l.starts_with("POST ")) { send("405 Method Not Allowed", "")?; continue; }
        match Json::parse(&String::from_utf8_lossy(&body)) {
            Err(e) => send("400 Bad Request", &Json::obj([("error", Json::str(e))]).write())?,
            Ok(j) if *j.get("id") == Json::Null => send("202 Accepted", "")?,
            Ok(j) => {
                let mut r = vec![("jsonrpc".to_string(), Json::str("2.0")), ("id".to_string(), j.get("id").clone())];
                r.push(match answer(&j, tools, ask) { Ok(x) => ("result".into(), x), Err(e) => ("error".into(), Json::obj([("code", Json::Num(-32601.0)), ("message", Json::str(e))])) });
                send("200 OK", &Json::Obj(r).write())?
            }
        }
    }
}

fn answer(j: &Json, tools: &Json, ask: &impl Fn(Call)) -> Result<Json, String> {
    Ok(match j.get("method").text().unwrap_or("") {
        "initialize" => Json::obj([
            ("protocolVersion", match j.get("params").get("protocolVersion") { Json::Null => Json::str("2025-03-26"), v => v.clone() }),
            ("capabilities", Json::obj([("tools", Json::obj([]))])),
            ("serverInfo", Json::obj([("name", Json::str("omfs-planner")), ("version", Json::str(env!("CARGO_PKG_VERSION")))])),
            ("instructions", Json::str("Planification chirurgicale maxillo-faciale. Unités : mm, repère LPS (+X gauche, +Y postérieur, +Z supérieur). Chaque commande est une étape annulable, comme un geste de l'utilisateur. N'utiliser qu'avec des cas anonymisés.")),
        ]),
        "ping" => Json::obj([]),
        "tools/list" => Json::obj([("tools", tools.clone())]),
        "tools/call" => {
            let p = j.get("params");
            let (tx, rx) = channel();
            ask(Call { tool: p.get("name").text().unwrap_or("").into(), args: p.get("arguments").clone(), reply: tx });
            let out = rx.recv_timeout(Duration::from_secs(900)).unwrap_or(Err("L'application n'a pas répondu".into()));
            let bad = out.is_err();
            let content = match out {
                Ok(Answer::Text(t)) | Err(t) => Json::obj([("type", Json::str("text")), ("text", Json::Str(t))]),
                Ok(Answer::Image(b)) => Json::obj([("type", Json::str("image")), ("mimeType", Json::str("image/png")), ("data", Json::Str(base64(&b)))]),
            };
            Json::obj([("content", Json::Arr(vec![content])), ("isError", Json::Bool(bad))])
        }
        m => return Err(format!("Méthode inconnue : {m}")),
    })
}

pub fn base64(b: &[u8]) -> String {
    const L: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len() * 4 / 3 + 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 { out.push(if k <= c.len() { L[(n >> (18 - 6 * k)) as usize & 63] as char } else { '=' }); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(port: u16, key: &str, extra: &str, body: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {key}\r\n{extra}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        s.shutdown(std::net::Shutdown::Write).unwrap();
        let mut t = String::new();
        s.read_to_string(&mut t).unwrap();
        t
    }

    #[test]
    fn answers_only_the_key() {
        let s = start(0, None, Json::Arr(vec![Json::obj([("name", Json::str("state"))])]), |c| { let _ = c.reply.send(if c.tool == "state" { Ok(Answer::Text(c.args.write())) } else { Ok(Answer::Image(vec![1, 2, 3, 4])) }); }).unwrap();
        assert_eq!(s.key.len(), 32);
        let call = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"state","arguments":{"a":1}}}"#;
        let t = post(s.port, &s.key, "", call);
        assert!(t.contains("200 OK") && t.contains(r#""id":7"#) && t.contains(r#"{\"a\":1}"#), "{t}");
        assert!(post(s.port, &s.key, "", &call.replace("state", "view")).contains(r#""data":"AQIDBA==""#));
        assert!(post(s.port, "wrong", "", call).contains("401"));
        assert!(post(s.port, &s.key, "Origin: http://site\r\n", call).contains("403"));
        assert!(post(s.port, &s.key, "", r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).contains(r#""name":"state""#));
        assert!(post(s.port, &s.key, "", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).contains("202"));
        let port = s.port;
        drop(s);
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }
}
