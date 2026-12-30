use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::IpAddr,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use uuid::Uuid;

pub const COOKIE_NAME: &str = "ufs_session";
pub const TOKEN_TTL: u64 = 30 * 60;
/// Long enough for a film with a break, in a player that cannot sign in again.
pub const LINK_TTL: u64 = 12 * 60 * 60;
const LINK_DOMAIN: &[u8] = b"ufs-link:";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub session: Uuid,
    pub peer: Uuid,
    pub expires: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkClaims {
    pub peer: Uuid,
    pub item: Uuid,
    pub expires: u64,
}

pub struct Security {
    pub id: Uuid,
    key: [u8; 32],
    pin_hash: [u8; 32],
    attempts: HashMap<IpAddr, (Instant, u16)>,
    global_attempts: (Instant, u16),
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn valid_pin(pin: &str) -> bool {
    ((4..=6).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit()))
        || ((8..=128).contains(&pin.len()) && !pin.chars().any(char::is_control))
}

impl Security {
    pub fn new(pin: &str) -> Self {
        let mut key = [0; 32];
        rand::thread_rng().fill_bytes(&mut key);
        Self {
            id: Uuid::new_v4(),
            key,
            pin_hash: Sha256::digest(pin.as_bytes()).into(),
            attempts: HashMap::new(),
            global_attempts: (Instant::now(), 0),
        }
    }

    /// Bound both per-origin guessing and the size of attacker-controlled state.
    pub fn allow_attempt(&mut self, ip: IpAddr) -> bool {
        let now = Instant::now();
        if now.duration_since(self.global_attempts.0) >= Duration::from_secs(60) {
            self.global_attempts = (now, 0);
            self.attempts
                .retain(|_, (at, _)| now.duration_since(*at) < Duration::from_secs(60));
        }
        if self.global_attempts.1 >= 100 {
            return false;
        }
        self.global_attempts.1 += 1;
        if !self.attempts.contains_key(&ip) && self.attempts.len() >= 4096 {
            return false;
        }
        let entry = self.attempts.entry(ip).or_insert((now, 0));
        if now.duration_since(entry.0) >= Duration::from_secs(60) {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 <= 5
    }

    pub fn verify_pin(&self, pin: &str) -> bool {
        let hash: [u8; 32] = Sha256::digest(pin.as_bytes()).into();
        bool::from(self.pin_hash.ct_eq(&hash))
    }

    pub fn issue(&self, peer: Uuid) -> String {
        let claims = Claims {
            session: self.id,
            peer,
            expires: unix_now() + TOKEN_TTL,
        };
        self.seal(
            b"",
            &serde_json::to_vec(&claims).expect("serializable claims"),
        )
    }

    pub fn verify(&self, token: &str) -> Option<Claims> {
        let claims: Claims = serde_json::from_slice(&self.open(b"", token)?).ok()?;
        (claims.session == self.id && claims.expires > unix_now()).then_some(claims)
    }

    /// Media players have no cookies. This link opens one movie and nothing else.
    pub fn issue_link(&self, peer: Uuid, item: Uuid) -> String {
        let claims = LinkClaims {
            peer,
            item,
            expires: unix_now() + LINK_TTL,
        };
        self.seal(
            LINK_DOMAIN,
            &serde_json::to_vec(&claims).expect("serializable claims"),
        )
    }

    pub fn verify_link(&self, token: &str) -> Option<LinkClaims> {
        let claims: LinkClaims = serde_json::from_slice(&self.open(LINK_DOMAIN, token)?).ok()?;
        (claims.expires > unix_now()).then_some(claims)
    }

    /// The domain keeps a movie link from ever being accepted as a session cookie.
    fn seal(&self, domain: &[u8], claims: &[u8]) -> String {
        let payload = URL_SAFE_NO_PAD.encode(claims);
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).expect("HMAC key");
        mac.update(domain);
        mac.update(payload.as_bytes());
        format!(
            "{payload}.{}",
            URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
        )
    }

    fn open(&self, domain: &[u8], token: &str) -> Option<Vec<u8>> {
        if token.len() > 1024 {
            return None;
        }
        let (payload, signature) = token.split_once('.')?;
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).ok()?;
        mac.update(domain);
        mac.update(payload.as_bytes());
        mac.verify_slice(&URL_SAFE_NO_PAD.decode(signature).ok()?)
            .ok()?;
        URL_SAFE_NO_PAD.decode(payload).ok()
    }
}

pub fn device_name(agent: &str) -> &'static str {
    let agent = agent.to_ascii_lowercase();
    if agent.contains("ipad") {
        "iPad"
    } else if agent.contains("iphone") || agent.contains("ipod") {
        "iPhone · Safari"
    } else if agent.contains("android") {
        "Android phone"
    } else if agent.contains("windows") {
        "Windows PC"
    } else if agent.contains("macintosh") {
        "Mac"
    } else if agent.contains("linux") {
        "Linux PC"
    } else {
        "Web browser"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_tokens_cannot_be_forged_or_reused_in_new_session() {
        let security = Security::new("123456");
        let peer = Uuid::new_v4();
        let token = security.issue(peer);
        assert_eq!(security.verify(&token).unwrap().peer, peer);
        assert!(security.verify(&(token.clone() + "x")).is_none());
        assert!(Security::new("123456").verify(&token).is_none());
        assert!(security.verify_pin("123456"));
        assert!(!security.verify_pin("000000"));
    }
    #[test]
    fn movie_links_and_session_tokens_are_not_interchangeable() {
        let security = Security::new("123456");
        let (peer, item) = (Uuid::new_v4(), Uuid::new_v4());
        let link = security.issue_link(peer, item);
        assert_eq!(security.verify_link(&link).unwrap().item, item);
        assert!(security.verify(&link).is_none());
        assert!(security.verify_link(&security.issue(peer)).is_none());
        assert!(Security::new("123456").verify_link(&link).is_none());
    }
    #[test]
    fn pins_and_rate_limits() {
        assert!(valid_pin("4821"));
        assert!(valid_pin("six words are stronger"));
        assert!(!valid_pin("123"));
        assert!(!valid_pin("abcdef"));
        let mut security = Security::new("4821");
        let ip = "192.168.1.2".parse().unwrap();
        for _ in 0..5 {
            assert!(security.allow_attempt(ip));
        }
        assert!(!security.allow_attempt(ip));
    }
}
