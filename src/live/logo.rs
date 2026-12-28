// Channel logos. Provider URLs are untrusted: each hop is resolved and
// checked, the checked address is pinned, the body is capped, and only bytes
// that decode as an image are re-encoded and served.
use super::*;
use std::net::Ipv4Addr;
use url::Host;
const URL_MAX: usize = 2048;
const BODY_MAX: usize = 2 << 20;
// Whole fetch, every hop included.
const DEADLINE: Duration = Duration::from_secs(5);
const HOPS: usize = 5;
const SIDE: usize = 256;
const SIDE_MAX: usize = 512;
// A broken logo is retried at most once per TTL.
const FAILED_TTL: Duration = Duration::from_secs(300);
const FAILED_MAX: usize = 1024;
// Raw upstream logo bytes kept briefly by tag so multiple requested sizes
// (e.g. 64, 80, 256) reuse one upstream fetch instead of hitting the CDN per size.
const RAW_TTL: Duration = Duration::from_secs(120);
const RAW_CACHE: usize = 16 << 20;
const RAW_ENTRIES: usize = 64;
const FETCHES: usize = 4;
pub(super) fn parse(s: &str) -> Option<Url> {
    let s = s.trim();
    if s.len() > URL_MAX {
        return None;
    }
    Url::parse(s)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
}
fn origin(u: &Url) -> Option<(String, u16)> {
    Some((u.host_str()?.to_owned(), u.port_or_known_default()?))
}
fn public4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || (a == 100 && b & 0xc0 == 64)
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && b & 0xfe == 18)
        || a >= 240)
}
fn embedded(hi: u16, lo: u16) -> Ipv4Addr {
    Ipv4Addr::from(((hi as u32) << 16) | lo as u32)
}
// Public unicast only. Forms that embed an IPv4 address are judged by it.
pub(super) fn public(ip: IpAddr) -> bool {
    let v6 = match ip {
        IpAddr::V4(v4) => return public4(v4),
        IpAddr::V6(v6) => v6,
    };
    if let Some(v4) = v6.to_ipv4_mapped() {
        return public4(v4);
    }
    let s = v6.segments();
    match s {
        [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => public4(embedded(hi, lo)),
        [0x2002, hi, lo, ..] => public4(embedded(hi, lo)),
        // Teredo and documentation.
        [0x2001, 0 | 0xdb8, ..] => false,
        // Global unicast is 2000::/3. Loopback, local and multicast are outside it.
        [x, ..] => x & 0xe000 == 0x2000,
    }
}
// DNS resolver for untrusted logo hosts: resolves once per connection and
// hands hyper only verified public unicast addresses, preventing DNS rebinding
// while allowing a shared pooled reqwest::Client (no per-hop TLS rebuilds).
struct SafePublicResolver;
impl reqwest::dns::Resolve for SafePublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|a| public(a.ip()))
                .collect();
            if addrs.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "no public address",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}
#[derive(Default)]
struct RawCache {
    entries: Map<String, (Instant, Bytes)>,
    bytes: usize,
}
impl RawCache {
    fn purge(&mut self) {
        self.entries.retain(|_, (at, data)| {
            let keep = at.elapsed() < RAW_TTL;
            if !keep {
                self.bytes -= data.len();
            }
            keep
        });
    }
    fn get(&mut self, tag: &str) -> Option<Bytes> {
        let (at, data) = self.entries.get(tag)?;
        if at.elapsed() >= RAW_TTL {
            let (_, old) = self.entries.remove(tag)?;
            self.bytes -= old.len();
            return None;
        }
        Some(data.clone())
    }
    fn put(&mut self, tag: String, data: Bytes) {
        if data.len() > RAW_CACHE {
            return;
        }
        self.purge();
        self.bytes += data.len();
        if let Some((_, old)) = self.entries.insert(tag, (Instant::now(), data)) {
            self.bytes -= old.len();
        }
        while self.bytes > RAW_CACHE || self.entries.len() > RAW_ENTRIES {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some((_, old)) = self.entries.remove(&oldest) {
                self.bytes -= old.len();
            }
        }
    }
    fn remove(&mut self, tag: &str) {
        if let Some((_, old)) = self.entries.remove(tag) {
            self.bytes -= old.len();
        }
    }
}
type FetchResult = std::result::Result<Bytes, Code>;
type FetchFlight = Arc<Mutex<Map<String, watch::Receiver<Option<FetchResult>>>>>;
struct FetchGuard {
    map: FetchFlight,
    tag: String,
    tx: watch::Sender<Option<FetchResult>>,
    done: bool,
}
impl FetchGuard {
    fn finish(mut self, res: FetchResult) {
        self.done = true;
        self.map.lock().unwrap().remove(&self.tag);
        let _ = self.tx.send(Some(res));
    }
}
impl Drop for FetchGuard {
    fn drop(&mut self) {
        if !self.done {
            self.map.lock().unwrap().remove(&self.tag);
        }
    }
}
pub(super) struct Logos {
    // Configured playlist and guide origins. Only these may resolve to a
    // private address, so LAN tuners work and other internal services do not.
    trusted: HashSet<(String, u16)>,
    public_client: Client,
    trusted_client: Client,
    fetches: tokio::sync::Semaphore,
    failed: Mutex<Map<String, Instant>>,
    raw: Mutex<RawCache>,
    fetching: FetchFlight,
}
impl Logos {
    pub(super) fn new(cfg: &Config) -> Self {
        let base = || {
            Client::builder()
                .user_agent(&cfg.user_agent)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(DEADLINE)
                .timeout(DEADLINE)
        };
        let public_client = base()
            .dns_resolver(Arc::new(SafePublicResolver))
            .build()
            .unwrap_or_else(|_| panic!("bad logo client configuration"));
        let trusted_client = base()
            .build()
            .unwrap_or_else(|_| panic!("bad logo client configuration"));
        Self {
            trusted: cfg
                .playlists
                .iter()
                .chain(&cfg.guides)
                .filter_map(|s| origin(&Url::parse(s).ok()?))
                .collect(),
            public_client,
            trusted_client,
            fetches: tokio::sync::Semaphore::new(FETCHES),
            failed: Default::default(),
            raw: Default::default(),
            fetching: Default::default(),
        }
    }
    fn failed(&self, tag: &str) -> bool {
        let failed = self.failed.lock().unwrap();
        failed.get(tag).is_some_and(|t| t.elapsed() < FAILED_TTL)
    }
    fn fail(&self, tag: &str) {
        self.raw.lock().unwrap().remove(tag);
        let mut failed = self.failed.lock().unwrap();
        failed.retain(|_, t| t.elapsed() < FAILED_TTL);
        if failed.len() >= FAILED_MAX
            && let Some(old) = failed.iter().min_by_key(|e| *e.1).map(|e| e.0.clone())
        {
            failed.remove(&old);
        }
        failed.insert(tag.to_owned(), Instant::now());
    }
    // Follow at most HOPS redirects by hand, checking each hop. Never HTTPS to HTTP.
    async fn fetch(&self, mut url: Url) -> Option<Bytes> {
        for _ in 0..=HOPS {
            let origin = origin(&url)?;
            let trusted = self.trusted.contains(&origin);
            match url.host()? {
                Host::Ipv4(ip) if !trusted && !public(ip.into()) => return None,
                Host::Ipv6(ip) if !trusted && !public(ip.into()) => return None,
                _ => {}
            }
            let client = if trusted {
                &self.trusted_client
            } else {
                &self.public_client
            };
            let mut res = client.get(url.clone()).send().await.ok()?;
            if res.status().is_redirection() {
                let to = res.headers().get("location")?.to_str().ok()?;
                let next = url.join(to).ok()?;
                if next.as_str().len() > URL_MAX
                    || !hop_allowed(Some(&url), &next, false)
                    || next.host_str().is_none()
                {
                    return None;
                }
                url = next;
                continue;
            }
            if !res.status().is_success()
                || res.content_length().is_some_and(|n| n > BODY_MAX as u64)
            {
                return None;
            }
            let cap = res
                .content_length()
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0)
                .min(BODY_MAX);
            let mut body = Vec::with_capacity(cap);
            while let Some(chunk) = res.chunk().await.ok()? {
                if body.len() + chunk.len() > BODY_MAX {
                    return None;
                }
                body.extend_from_slice(&chunk);
            }
            return Some(Bytes::from(body));
        }
        None
    }
    // Fetch raw logo bytes by tag, coalescing concurrent upstream requests and
    // reusing briefly cached bytes across multiple requested sizes.
    async fn fetch_raw(&self, url: Url, tag: &str) -> Result<Bytes> {
        loop {
            if let Some(hit) = self.raw.lock().unwrap().get(tag) {
                return Ok(hit);
            }
            if self.failed(tag) {
                return Err(MISS);
            }
            enum FetchRole {
                Wait(watch::Receiver<Option<FetchResult>>),
                Lead(FetchGuard),
            }
            let role = {
                let mut map = self.fetching.lock().unwrap();
                if let Some(rx) = map.get(tag) {
                    FetchRole::Wait(rx.clone())
                } else {
                    let (tx, rx) = watch::channel(None);
                    map.insert(tag.to_owned(), rx);
                    FetchRole::Lead(FetchGuard {
                        map: self.fetching.clone(),
                        tag: tag.to_owned(),
                        tx,
                        done: false,
                    })
                }
            };
            let guard = match role {
                FetchRole::Wait(mut rx) => {
                    let mut got = None;
                    loop {
                        if let Some(res) = rx.borrow_and_update().clone() {
                            got = Some(res);
                            break;
                        }
                        if rx.changed().await.is_err() {
                            break;
                        }
                    }
                    if let Some(res) = got {
                        return res;
                    }
                    continue;
                }
                FetchRole::Lead(guard) => guard,
            };
            if let Some(hit) = self.raw.lock().unwrap().get(tag) {
                guard.finish(Ok(hit.clone()));
                return Ok(hit);
            }
            let _permit = self.fetches.acquire().await.map_err(|_| ERR)?;
            if let Some(hit) = self.raw.lock().unwrap().get(tag) {
                guard.finish(Ok(hit.clone()));
                return Ok(hit);
            }
            if self.failed(tag) {
                guard.finish(Err(MISS));
                return Err(MISS);
            }
            let res = match tokio::time::timeout(DEADLINE, self.fetch(url.clone())).await {
                Ok(Some(data)) => {
                    self.raw.lock().unwrap().put(tag.to_owned(), data.clone());
                    Ok(data)
                }
                _ => {
                    self.fail(tag);
                    Err(MISS)
                }
            };
            guard.finish(res.clone());
            return res;
        }
    }
    // Fit the logo in the requested box, at most SIDE_MAX, and keep
    // transparency: PNG unless WebP or JPEG is asked for.
    pub(super) async fn serve(&self, art: &library::Art, url: Url, tag: &str, r: &Call) -> Result {
        let side = |a: &str, b: &str| r.num(a).or(r.num(b)).unwrap_or(SIDE).clamp(1, SIDE_MAX);
        let (w, h) = (side("width", "maxwidth"), side("height", "maxheight"));
        let fmt = match r.get("format").to_ascii_lowercase().as_str() {
            "webp" => "webp",
            "jpg" | "jpeg" => "jpeg",
            _ => "png",
        };
        // Only JPEG output once flattened transparency, so only it gets a new key.
        let ver = if fmt == "jpeg" { "logo-v2" } else { "logo" };
        let k = hash(&format!("{ver}\n{tag}\n{w}x{h}\n{fmt}"))[..32].to_owned();
        if let Some(hit) = art.cached(&k).await? {
            return Ok(hit);
        }
        if self.failed(tag) {
            return Err(MISS);
        }
        let data = self.fetch_raw(url, tag).await?;
        let res = art.logo(k, data, w as u32, h as u32, fmt, r.ip).await;
        if res.is_err() && res.as_ref().err() != Some(&Code::TOO_MANY_REQUESTS) {
            self.fail(tag)
        }
        res
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_public_unicast_addresses_pass() {
        for (ip, ok) in [
            ("8.8.8.8", true),
            ("2606:4700::1111", true),
            ("::ffff:8.8.8.8", true),
            ("127.0.0.1", false),
            ("10.1.2.3", false),
            ("172.16.0.1", false),
            ("192.168.1.1", false),
            ("169.254.169.254", false),
            ("100.64.0.1", false),
            ("0.0.0.0", false),
            ("224.0.0.1", false),
            ("255.255.255.255", false),
            ("::1", false),
            ("::", false),
            ("fe80::1", false),
            ("fd12::1", false),
            ("ff02::1", false),
            ("::ffff:127.0.0.1", false),
            ("64:ff9b::a9fe:a9fe", false),
            ("2002:c0a8:101::1", false),
            ("2001:db8::1", false),
        ] {
            assert_eq!(public(ip.parse().unwrap()), ok, "{ip}");
        }
    }
}
