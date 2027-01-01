//! Your phone as a helper (S15-T16): a page the app serves on the home network, opened by
//! scanning a QR code, with no app to install. It has a shortcut pad (undo, redo, tools,
//! brush size, frames, play), a colour picker from the phone's camera, the project's
//! references to look at, and the cut playing.
//!
//! - **Paired by the code:** every request carries the secret in the QR code's address
//!   (`k`); anything without it is turned away. Without a camera that reads codes, the
//!   phone opens the short address and types the 6-digit [`Shared::pin`] instead, which
//!   gives it the secret; five wrong tries lock it for a minute. The server only runs while the helper is
//!   on, and stops when it's turned off or the app closes.
//! - **What the phone sends** arrives as [`Event`]s on a channel, and the app is woken for
//!   them; the shortcut pad's buttons are the app's own shortcuts ([`PAD`]), pressed as
//!   their keys.
//! - **What the phone shows** (the references, the cut's frames) the app puts in
//!   [`Shared`]; the frames are made when the phone asks for them.
//! - The camera colour picker takes a photo (the browser's file input with the camera:
//!   live camera pages need HTTPS, which a page on the home network doesn't have), then a
//!   tap on it picks the colour.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The port it listens on (the next free one if that's taken), so a firewall can let it
/// through once.
pub const PORT: u16 = 47615;

/// The shortcut pad's buttons: the shortcut each presses (`shortcuts::ACTIONS`' ids) and
/// its label.
pub const PAD: [(&str, &str); 12] = [
    ("undo", "Undo"),
    ("redo", "Redo"),
    ("brush", "Brush"),
    ("eraser", "Eraser"),
    ("picker", "Eyedropper"),
    ("fill", "Fill"),
    ("smaller", "Smaller"),
    ("bigger", "Bigger"),
    ("prev-frame", "◀ Frame"),
    ("next-frame", "Frame ▶"),
    ("play", "Play"),
    ("onion", "Onion skin"),
];

/// The most frames the phone is sent of a cut.
pub const MOST_FRAMES: usize = 96;

/// What the phone did.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// a shortcut pad button (one of [`PAD`]'s ids)
    Tap(&'static str),
    /// a colour picked from the camera
    Colour([u8; 3]),
    /// the page opened (the phone is paired)
    Seen,
}

/// What the phone is shown, kept up to date by the app.
#[derive(Debug, Default)]
pub struct Shared {
    /// the project's name
    pub title: String,
    /// the references: name and the picture file's bytes
    pub refs: Vec<(String, Arc<Vec<u8>>)>,
    /// the open cut's frames (PNG), and its frames a second
    pub frames: Vec<Arc<Vec<u8>>>,
    pub fps: u32,
    /// the phone asked for the cut's frames: the app makes them, then clears this
    pub want_frames: bool,
    /// the 6-digit code typed on a phone instead of scanning (new each time it's on)
    pub pin: String,
    /// wrong codes typed since the last right one, and when typing is let again
    pub misses: u32,
    pub locked_until: Option<std::time::Instant>,
}

/// Wrong codes before typing is locked, and for how long.
pub const MISSES: u32 = 5;
pub const LOCKED: Duration = Duration::from_secs(60);

/// A 6-digit code from the secret.
fn pin_of(token: &str) -> String {
    let v = u64::from_str_radix(&token[..token.len().min(15)], 16).unwrap_or(0);
    format!("{:06}", v % 1_000_000)
}

/// The helper's server, running.
pub struct Server {
    /// the address phones use (this computer's on the home network)
    pub addr: SocketAddr,
    pub token: String,
    pub rx: Receiver<Event>,
    pub shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// Starts listening: on every network (`local_only`: this computer only, for tests).
    /// `wake` is called after each thing the phone does.
    pub fn start(local_only: bool, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Server, String> {
        let ip = if local_only {
            [127, 0, 0, 1]
        } else {
            [0, 0, 0, 0]
        };
        let listener = (PORT..PORT + 20)
            .find_map(|p| TcpListener::bind(SocketAddr::from((ip, p))).ok())
            .or_else(|| TcpListener::bind(SocketAddr::from((ip, 0))).ok())
            .ok_or("Couldn't listen on the network.")?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let host = if local_only {
            std::net::IpAddr::from([127, 0, 0, 1])
        } else {
            lan_ip().unwrap_or(std::net::IpAddr::from([127, 0, 0, 1]))
        };
        let token = token();
        let (tx, rx) = channel();
        let shared = Arc::new(Mutex::new(Shared {
            fps: 24,
            pin: pin_of(&token),
            ..Shared::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (token, shared, stop) = (token.clone(), shared.clone(), stop.clone());
            std::thread::Builder::new()
                .name("phone helper".into())
                .spawn(move || run(listener, &token, &tx, &shared, &stop, &*wake))
                .map_err(|e| e.to_string())?
        };
        Ok(Server {
            addr: SocketAddr::new(host, port),
            token,
            rx,
            shared,
            stop,
            thread: Some(thread),
        })
    }

    /// The address to open on the phone (the QR code's).
    pub fn url(&self) -> String {
        format!("http://{}/?k={}", self.addr, self.token)
    }

    /// The short address to type on the phone instead (then its code, [`Server::pin`]).
    pub fn address(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// The 6-digit code typed on the phone at [`Server::address`].
    pub fn pin(&self) -> String {
        self.shared
            .lock()
            .map(|s| s.pin.clone())
            .unwrap_or_default()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// This computer's address on the home network: the one a packet out would leave from (no
/// packet is sent).
fn lan_ip() -> Option<std::net::IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    Some(s.local_addr().ok()?.ip()).filter(|ip| !ip.is_unspecified())
}

/// A fresh secret (128 bits, from the system's random seed).
pub(crate) fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let part = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        h.finish()
    };
    format!("{:016x}{:016x}", part(), part())
}

fn run(
    listener: TcpListener,
    token: &str,
    tx: &Sender<Event>,
    shared: &Mutex<Shared>,
    stop: &AtomicBool,
    wake: &(dyn Fn() + Send + Sync),
) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((st, _)) => {
                if let Some(ev) = serve(st, token, shared) {
                    if tx.send(ev).is_err() {
                        return;
                    }
                    wake();
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// One request read and answered: what the phone did, if anything.
fn serve(mut st: TcpStream, token: &str, shared: &Mutex<Shared>) -> Option<Event> {
    let _ = st.set_nonblocking(false);
    let _ = st.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = st.set_write_timeout(Some(Duration::from_secs(10)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    // (the whole request within a few seconds: one visitor at a time is served, so one that
    // sends a byte now and then can't keep the phone waiting)
    let began = std::time::Instant::now();
    while !buf.windows(4).any(|w| w == b"\r\n\r\n")
        && buf.len() < 16 * 1024
        && began.elapsed() < Duration::from_secs(4)
    {
        match st.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&buf);
    let line = head.lines().next().unwrap_or("");
    let mut parts = line.split(' ');
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/"));
    let reply = answer(method, target, token, shared);
    let _ = st.write_all(
        format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            reply.status,
            match reply.status {
                200 => "OK",
                204 => "No Content",
                403 => "Forbidden",
                _ => "Not Found",
            },
            reply.kind,
            reply.body.len()
        )
        .as_bytes(),
    );
    let _ = st.write_all(&reply.body);
    reply.event
}

/// An answer: its status, content type and body, and what the phone did.
#[derive(Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub kind: &'static str,
    pub body: Vec<u8>,
    pub event: Option<Event>,
}

fn reply(status: u16, kind: &'static str, body: impl Into<Vec<u8>>) -> Reply {
    Reply {
        status,
        kind,
        body: body.into(),
        event: None,
    }
}

/// `%xx` and `+` decoded.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push((h * 16 + l) as u8);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A picture file's type, from its first bytes.
fn picture_kind(b: &[u8]) -> &'static str {
    if b.starts_with(b"\x89PNG") {
        "image/png"
    } else if b.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        "image/webp"
    } else if b.starts_with(b"GIF8") {
        "image/gif"
    } else {
        "application/octet-stream"
    }
}

/// The answer to `method target` (the path and its query).
pub fn answer(method: &str, target: &str, token: &str, shared: &Mutex<Shared>) -> Reply {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let q: HashMap<String, String> = query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (decode(k), decode(v)))
        .collect();
    if q.get("k").map(String::as_str) != Some(token) {
        return match (method, path) {
            // no secret yet: the page to type the 6-digit code on
            ("GET", "/") => reply(200, "text/html; charset=utf-8", PAIR_PAGE),
            ("POST", "/pair") => pair(q.get("c").map(String::as_str), token, shared),
            _ => reply(
                403,
                "text/plain; charset=utf-8",
                "Scan the code in Krayumi's Phone helper again.",
            ),
        };
    }
    let index = || q.get("i").and_then(|i| i.parse::<usize>().ok());
    let json = |v: serde_json::Value| reply(200, "application/json", v.to_string());
    match (method, path) {
        ("GET", "/") => reply(200, "text/html; charset=utf-8", PAGE),
        ("GET", "/hello") => {
            let sh = shared.lock().unwrap_or_else(|e| e.into_inner());
            let mut r = json(serde_json::json!({
                "title": sh.title,
                "pad": PAD.iter().map(|(id, label)| [id, label]).collect::<Vec<_>>(),
            }));
            r.event = Some(Event::Seen);
            r
        }
        ("POST", "/tap") => match q
            .get("a")
            .and_then(|a| PAD.iter().find(|(id, _)| *id == a.as_str()))
        {
            Some(&(id, _)) => Reply {
                event: Some(Event::Tap(id)),
                ..reply(204, "text/plain", "")
            },
            None => reply(404, "text/plain", "No such button."),
        },
        ("POST", "/colour") => {
            let c = q
                .get("c")
                .map(|c| c.trim_start_matches('#'))
                .filter(|c| c.len() == 6)
                .and_then(|c| u32::from_str_radix(c, 16).ok());
            match c {
                Some(v) => Reply {
                    event: Some(Event::Colour([(v >> 16) as u8, (v >> 8) as u8, v as u8])),
                    ..reply(204, "text/plain", "")
                },
                None => reply(404, "text/plain", "Not a colour."),
            }
        }
        ("GET", "/refs") => {
            let sh = shared.lock().unwrap_or_else(|e| e.into_inner());
            json(serde_json::Value::Array(
                sh.refs
                    .iter()
                    .enumerate()
                    .map(|(i, (name, _))| serde_json::json!({ "i": i, "name": name }))
                    .collect(),
            ))
        }
        ("GET", "/ref") => {
            let sh = shared.lock().unwrap_or_else(|e| e.into_inner());
            match index().and_then(|i| sh.refs.get(i)) {
                Some((_, b)) => reply(200, picture_kind(b), b.as_slice()),
                None => reply(404, "text/plain", "No such picture."),
            }
        }
        // asked for: the app makes them, and the phone asks again until they're there
        ("POST", "/frames") => {
            let mut sh = shared.lock().unwrap_or_else(|e| e.into_inner());
            sh.want_frames = true;
            sh.frames.clear();
            json(serde_json::json!({ "ready": false }))
        }
        ("GET", "/frames") => {
            let sh = shared.lock().unwrap_or_else(|e| e.into_inner());
            json(serde_json::json!({
                "ready": !sh.want_frames,
                "n": sh.frames.len(),
                "fps": sh.fps.max(1),
            }))
        }
        ("GET", "/frame") => {
            let sh = shared.lock().unwrap_or_else(|e| e.into_inner());
            match index().and_then(|i| sh.frames.get(i)) {
                Some(b) => reply(200, "image/png", b.as_slice()),
                None => reply(404, "text/plain", "No such frame."),
            }
        }
        _ => reply(404, "text/plain", "Not here."),
    }
}

/// A typed code: the secret when it's right; wrong ones counted, and locked a while after
/// [`MISSES`].
fn pair(code: Option<&str>, token: &str, shared: &Mutex<Shared>) -> Reply {
    let mut sh = shared.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    if sh.locked_until.is_some_and(|t| now < t) {
        return reply(
            403,
            "application/json",
            serde_json::json!({ "error": "Too many wrong codes: wait a minute, then try again." })
                .to_string(),
        );
    }
    sh.locked_until = None;
    let typed: String = code
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    if !sh.pin.is_empty() && typed == sh.pin {
        sh.misses = 0;
        return reply(
            200,
            "application/json",
            serde_json::json!({ "k": token }).to_string(),
        );
    }
    sh.misses += 1;
    if sh.misses >= MISSES {
        sh.misses = 0;
        sh.locked_until = Some(now + LOCKED);
    }
    reply(
        403,
        "application/json",
        serde_json::json!({ "error": "That's not the code: check the one in Krayumi." })
            .to_string(),
    )
}

/// The page a phone without the secret gets: type the 6-digit code Krayumi shows.
const PAIR_PAGE: &str = r##"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Krayumi helper</title>
<style>
body{margin:0;font:16px system-ui,sans-serif;background:#FBF8F3;color:#16161A;padding:24px}
h1{font-size:20px;margin:0 0 8px}p{color:#6B6B72}
input{width:100%;box-sizing:border-box;font:700 32px system-ui;letter-spacing:8px;text-align:center;padding:12px;border-radius:14px;border:2px solid #0002}
button{width:100%;margin-top:12px;padding:14px;border:0;border-radius:14px;background:#E8492F;color:#fff;font:700 16px system-ui}
#say{min-height:22px}
</style></head><body>
<h1>Krayumi helper</h1>
<p>Type the 6-digit code shown in Krayumi's Phone helper.</p>
<input id="c" inputmode="numeric" autocomplete="one-time-code" maxlength="6" placeholder="000000" autofocus>
<button id="go">Pair</button>
<p id="say"></p>
<script>
const go=async()=>{const c=document.getElementById('c').value.replace(/\D/g,'');
 const r=await fetch('/pair?c='+c,{method:'POST'});const j=await r.json().catch(()=>({}));
 if(j.k){location.replace('/?k='+encodeURIComponent(j.k));}
 else document.getElementById('say').textContent=j.error||'That didn\'t work: try again.';};
document.getElementById('go').onclick=go;
document.getElementById('c').addEventListener('keydown',e=>{if(e.key==='Enter')go();});
</script></body></html>
"##;

/// The phone's page: four tabs (Pad, Colour, References, Play), no files of its own.
const PAGE: &str = r##"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>Krayumi helper</title>
<style>
*{box-sizing:border-box;-webkit-tap-highlight-color:transparent}
body{margin:0;font:16px system-ui,sans-serif;background:#FBF8F3;color:#16161A}
header{padding:14px 16px 8px;font-weight:800;font-size:18px}
header small{display:block;font-weight:500;font-size:13px;color:#6B6B72}
nav{display:flex;gap:6px;padding:0 12px 10px}
nav button{flex:1;padding:10px 4px;border:0;border-radius:12px;background:#EFEAE2;font:600 14px system-ui}
nav button.on{background:#E8492F;color:#fff}
section{display:none;padding:0 12px 24px}section.on{display:block}
.pad{display:grid;grid-template-columns:repeat(3,1fr);gap:10px}
.pad button{height:78px;border:0;border-radius:16px;background:#fff;box-shadow:0 1px 3px #0002;font:700 16px system-ui}
.pad button:active{background:#E8492F;color:#fff}
canvas,img.big{width:100%;border-radius:12px;background:#EFEAE2;touch-action:none}
.row{display:flex;gap:10px;align-items:center;margin:10px 0}
.sw{width:56px;height:56px;border-radius:14px;border:2px solid #0002}
.go{flex:1;padding:14px;border:0;border-radius:14px;background:#E8492F;color:#fff;font:700 16px system-ui}
.file{display:block;padding:14px;border-radius:14px;background:#fff;text-align:center;font-weight:700;box-shadow:0 1px 3px #0002}
.refs{display:grid;grid-template-columns:repeat(2,1fr);gap:8px}
.refs img{width:100%;aspect-ratio:1;object-fit:cover;border-radius:10px;background:#EFEAE2}
#say{color:#6B6B72;font-size:14px;min-height:20px}
</style></head><body>
<header>Krayumi helper<small id="title">Connecting…</small></header>
<nav><button data-t="pad" class="on">Pad</button><button data-t="colour">Colour</button><button data-t="refs">References</button><button data-t="play">Play</button></nav>
<section id="pad" class="on"><div class="pad" id="buttons"></div></section>
<section id="colour">
<label class="file">Take a photo<input id="photo" type="file" accept="image/*" capture="environment" hidden></label>
<p id="say">Take a photo, then tap the colour you want.</p>
<canvas id="cv" width="10" height="10"></canvas>
<div class="row"><div class="sw" id="sw"></div><button class="go" id="send" disabled>Send to Krayumi</button></div>
</section>
<section id="refs"><div class="refs" id="list"></div><img class="big" id="big" hidden></section>
<section id="play"><button class="go" id="get">Play the cut</button><p id="psay"></p><img class="big" id="frame"></section>
<script>
const k=new URLSearchParams(location.search).get('k');
const q=(p,o)=>fetch(p+(p.includes('?')?'&':'?')+'k='+encodeURIComponent(k),o);
document.querySelectorAll('nav button').forEach(b=>b.onclick=()=>{
 document.querySelectorAll('nav button,section').forEach(x=>x.classList.remove('on'));
 b.classList.add('on');document.getElementById(b.dataset.t).classList.add('on');
 if(b.dataset.t==='refs')refs();});
q('/hello').then(r=>r.json()).then(h=>{
 document.getElementById('title').textContent=h.title?('Paired with '+h.title):'Paired';
 const box=document.getElementById('buttons');
 h.pad.forEach(([id,label])=>{const b=document.createElement('button');b.textContent=label;
  b.onclick=()=>{q('/tap?a='+id,{method:'POST'});if(navigator.vibrate)navigator.vibrate(15)};box.appendChild(b);});
}).catch(()=>document.getElementById('title').textContent='Not connected: scan the code again');
// the colour from a photo
const cv=document.getElementById('cv'),cx=cv.getContext('2d',{willReadFrequently:true});
let hex=null;
document.getElementById('photo').onchange=e=>{const f=e.target.files[0];if(!f)return;
 const img=new Image();img.onload=()=>{const s=Math.min(1,1200/Math.max(img.width,img.height));
  cv.width=img.width*s;cv.height=img.height*s;cx.drawImage(img,0,0,cv.width,cv.height);};
 img.src=URL.createObjectURL(f);};
cv.onpointerdown=e=>{const r=cv.getBoundingClientRect();
 const x=Math.round((e.clientX-r.left)/r.width*cv.width),y=Math.round((e.clientY-r.top)/r.height*cv.height);
 const d=cx.getImageData(Math.max(0,x-2),Math.max(0,y-2),5,5).data;let c=[0,0,0],n=0;
 for(let i=0;i<d.length;i+=4){c[0]+=d[i];c[1]+=d[i+1];c[2]+=d[i+2];n++;}
 hex=c.map(v=>Math.round(v/n).toString(16).padStart(2,'0')).join('');
 document.getElementById('sw').style.background='#'+hex;document.getElementById('send').disabled=false;};
document.getElementById('send').onclick=()=>{if(hex)q('/colour?c='+hex,{method:'POST'}).then(()=>{
 document.getElementById('say').textContent='Sent #'+hex+': it\'s your colour now.';});};
// the references
function refs(){q('/refs').then(r=>r.json()).then(l=>{const box=document.getElementById('list');box.innerHTML='';
 if(!l.length)box.textContent='This project has no reference pictures.';
 l.forEach(x=>{const i=document.createElement('img');i.src='/ref?i='+x.i+'&k='+k;i.alt=x.name;
  i.onclick=()=>{const b=document.getElementById('big');b.src=i.src;b.hidden=false;b.scrollIntoView();};box.appendChild(i);});});}
// the cut, playing
let timer=null;
document.getElementById('get').onclick=async()=>{clearInterval(timer);const say=document.getElementById('psay');
 say.textContent='Making the frames…';await q('/frames',{method:'POST'});
 let f;for(let t=0;t<120;t++){f=await (await q('/frames')).json();if(f.ready)break;await new Promise(r=>setTimeout(r,500));}
 if(!f.ready||!f.n){say.textContent='No frames came: try again.';return;}
 const imgs=[];for(let i=0;i<f.n;i++){const im=new Image();im.src='/frame?i='+i+'&k='+k;imgs.push(im);}
 say.textContent=f.n+' frames at '+f.fps+' a second';let i=0;const el=document.getElementById('frame');
 timer=setInterval(()=>{el.src=imgs[i].src;i=(i+1)%imgs.length;},1000/f.fps);};
</script></body></html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    fn shared() -> Mutex<Shared> {
        Mutex::new(Shared {
            title: "Wake up".into(),
            refs: vec![("Cat".into(), Arc::new(b"\x89PNG....".to_vec()))],
            frames: Vec::new(),
            fps: 12,
            want_frames: false,
            pin: "123456".into(),
            misses: 0,
            locked_until: None,
        })
    }

    /// Without a camera that reads codes: the short address shows a page to type the
    /// 6-digit code on, the right code gives the secret, five wrong ones lock it a minute.
    #[test]
    fn a_typed_code_pairs_and_guessing_is_locked_out() {
        let sh = shared();
        let page = answer("GET", "/", "secret", &sh);
        assert_eq!(page.status, 200);
        assert!(String::from_utf8_lossy(&page.body).contains("6-digit code"));
        let ok = answer("POST", "/pair?c=123456", "secret", &sh);
        assert_eq!(ok.status, 200);
        let v: serde_json::Value = serde_json::from_slice(&ok.body).unwrap();
        assert_eq!(v["k"], "secret");
        // (spaces typed in it are fine)
        assert_eq!(answer("POST", "/pair?c=123+456", "secret", &sh).status, 200);
        for _ in 0..MISSES {
            let r = answer("POST", "/pair?c=000000", "secret", &sh);
            assert_eq!(r.status, 403);
            assert!(!String::from_utf8_lossy(&r.body).contains("secret"));
        }
        // locked: even the right code waits
        let r = answer("POST", "/pair?c=123456", "secret", &sh);
        assert_eq!(r.status, 403);
        assert!(String::from_utf8_lossy(&r.body).contains("wait a minute"));
        // a minute later it's let again
        sh.lock().unwrap().locked_until = Some(std::time::Instant::now());
        assert_eq!(answer("POST", "/pair?c=123456", "secret", &sh).status, 200);
        // and the page with the secret is the helper itself
        let full = answer("GET", "/?k=secret", "secret", &sh);
        assert!(String::from_utf8_lossy(&full.body).contains("Pad"));
    }

    #[test]
    fn a_pin_is_six_digits_and_follows_the_secret() {
        let a = pin_of("0123456789abcdef0123456789abcdef");
        assert_eq!(a.len(), 6);
        assert!(a.chars().all(|c| c.is_ascii_digit()));
        assert_ne!(a, pin_of("fedcba9876543210fedcba9876543210"));
        assert_eq!(pin_of(""), "000000");
    }

    #[test]
    fn nothing_without_the_code() {
        let sh = shared();
        for (m, t) in [
            ("POST", "/tap?a=undo"),
            ("POST", "/tap?a=undo&k=wrong"),
            ("GET", "/ref?i=0"),
        ] {
            let r = answer(m, t, "secret", &sh);
            assert_eq!((r.status, r.event), (403, None), "{m} {t}");
        }
    }

    #[test]
    fn the_pad_the_colour_and_the_references_answer() {
        let sh = shared();
        let page = answer("GET", "/?k=secret", "secret", &sh);
        assert_eq!(page.status, 200);
        assert!(String::from_utf8_lossy(&page.body).contains("Krayumi helper"));
        let hello = answer("GET", "/hello?k=secret", "secret", &sh);
        assert_eq!(hello.event, Some(Event::Seen));
        let v: serde_json::Value = serde_json::from_slice(&hello.body).unwrap();
        assert_eq!(v["title"], "Wake up");
        assert_eq!(v["pad"].as_array().unwrap().len(), PAD.len());
        let tap = answer("POST", "/tap?a=undo&k=secret", "secret", &sh);
        assert_eq!((tap.status, tap.event), (204, Some(Event::Tap("undo"))));
        // only the pad's buttons
        let r = answer("POST", "/tap?a=quit&k=secret", "secret", &sh);
        assert_eq!((r.status, r.event), (404, None));
        let c = answer("POST", "/colour?c=e8492f&k=secret", "secret", &sh);
        assert_eq!(c.event, Some(Event::Colour([0xe8, 0x49, 0x2f])));
        let c = answer("POST", "/colour?c=%23E8492F&k=secret", "secret", &sh);
        assert_eq!(c.event, Some(Event::Colour([0xe8, 0x49, 0x2f])));
        assert_eq!(
            answer("POST", "/colour?c=red&k=secret", "secret", &sh).event,
            None
        );
        let l = answer("GET", "/refs?k=secret", "secret", &sh);
        let v: serde_json::Value = serde_json::from_slice(&l.body).unwrap();
        assert_eq!(v[0]["name"], "Cat");
        let p = answer("GET", "/ref?i=0&k=secret", "secret", &sh);
        assert_eq!((p.status, p.kind), (200, "image/png"));
        assert_eq!(
            answer("GET", "/ref?i=5&k=secret", "secret", &sh).status,
            404
        );
    }

    #[test]
    fn frames_are_asked_for_then_made_then_sent() {
        let sh = shared();
        answer("POST", "/frames?k=secret", "secret", &sh);
        let v: serde_json::Value =
            serde_json::from_slice(&answer("GET", "/frames?k=secret", "secret", &sh).body).unwrap();
        assert_eq!(v["ready"], false);
        assert!(sh.lock().unwrap().want_frames);
        // (the app makes them)
        {
            let mut s = sh.lock().unwrap();
            s.frames = (0..3).map(|_| Arc::new(vec![1, 2, 3])).collect();
            s.want_frames = false;
        }
        let v: serde_json::Value =
            serde_json::from_slice(&answer("GET", "/frames?k=secret", "secret", &sh).body).unwrap();
        assert_eq!(
            (v["ready"].as_bool(), v["n"].as_u64(), v["fps"].as_u64()),
            (Some(true), Some(3), Some(12))
        );
        assert_eq!(
            answer("GET", "/frame?i=2&k=secret", "secret", &sh).body,
            [1, 2, 3]
        );
    }

    #[test]
    fn every_pad_button_is_a_shortcut() {
        for (id, _) in PAD {
            assert!(
                crate::shell::shortcuts::ACTIONS.iter().any(|a| a.id == id),
                "{id} isn't a shortcut"
            );
        }
    }

    /// Done when (S15-T16): a phone paired undoes, switches tools and sends a colour: here
    /// over a real connection, the app woken for each.
    #[test]
    fn a_phone_over_the_network_undoes_switches_tools_and_sends_a_colour() {
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let w = woken.clone();
        let server = Server::start(
            true,
            Arc::new(move || {
                w.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .unwrap();
        let url = server.url();
        assert!(url.contains(&server.token));
        let send = |method: &str, path: &str| -> String {
            let mut st = TcpStream::connect(server.addr).unwrap();
            write!(
                st,
                "{method} {path}{}k={} HTTP/1.1\r\nHost: x\r\n\r\n",
                if path.contains('?') { "&" } else { "?" },
                server.token
            )
            .unwrap();
            let mut out = String::new();
            let _ = st.read_to_string(&mut out);
            out
        };
        assert!(send("GET", "/hello").starts_with("HTTP/1.1 200"));
        assert!(send("POST", "/tap?a=undo").starts_with("HTTP/1.1 204"));
        assert!(send("POST", "/tap?a=eraser").starts_with("HTTP/1.1 204"));
        assert!(send("POST", "/colour?c=3366cc").starts_with("HTTP/1.1 204"));
        let got: Vec<Event> = (0..4)
            .map(|_| server.rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(
            got,
            [
                Event::Seen,
                Event::Tap("undo"),
                Event::Tap("eraser"),
                Event::Colour([0x33, 0x66, 0xcc])
            ]
        );
        // (the server queues each event, then wakes the app: the last wake can come a moment
        // after its event is read here, so it's waited for)
        let t0 = std::time::Instant::now();
        while woken.load(Ordering::Relaxed) < 4 && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(woken.load(Ordering::Relaxed), 4);
        drop(server);
    }

    #[test]
    fn addresses_decode() {
        assert_eq!(decode("a%20b+c%2"), "a b c%2");
        assert_eq!(decode("%E2%97%80"), "◀");
    }
}
