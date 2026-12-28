//! Short codes (`7M4P-K2QX`): what people send each other, instead of the whole invite.
//!
//! An invite ([`Invite`]) carries the session's secret and where its members are, which makes
//! it long. A short code is only a **doorbell**: whoever hosts listens at an address worked
//! out from the code, and hands the invite to whoever rings there. No server of ours is in
//! it: iroh's address lookup finds the doorbell, as it finds any app.
//!
//! - **The code comes from the project's secret**, so it stays the same when the host
//!   changes (the new host listens at the same address) and when a session is taken up again.
//! - **The code is the key to the doorbell**: its address is a key pair made from the code,
//!   slowly on purpose, so going through every code to find one isn't worth anyone's while.
//!   The secret can't be worked out from the code; it's only told over the encrypted
//!   connection to someone who has it.
//! - **8 characters of 30** (no 0 or O, 1, I or L, U): nothing to mix up when it's read out.
//!   Small letters, spaces and a missing dash are fine.

use std::time::Duration;

use iroh::endpoint::Connection;
use iroh::{Endpoint, EndpointId, SecretKey};

use crate::invite::Invite;
use crate::session::bind;
use crate::{Error, Relays, Result, err};

const ALPN: &[u8] = b"krayumi/doorbell/1";
const LETTERS: &[u8; 30] = b"23456789ABCDEFGHJKMNPQRSTVWXYZ";
const LEN: usize = 8;
/// how often the code is hashed on its way to the doorbell's key
const SLOW: usize = 1 << 19;
/// how long to go on ringing (a host that just started takes a moment to be found)
const RING: Duration = Duration::from_secs(12);
/// one try
const TRY: Duration = Duration::from_secs(8);
/// an invite is far shorter
const MAX_INVITE: usize = 4096;

/// The short code of the project with this secret.
pub(crate) fn code_of(key: &[u8; 32]) -> String {
    let h = blake3::keyed_hash(key, b"krayumi short code v1");
    let mut n = u128::from_le_bytes(h.as_bytes()[..16].try_into().expect("16 bytes"));
    let mut code = String::with_capacity(LEN + 1);
    for i in 0..LEN {
        if i == LEN / 2 {
            code.push('-');
        }
        code.push(LETTERS[(n % 30) as usize] as char);
        n /= 30;
    }
    code
}

/// The short code in what someone typed or pasted, as it's written (`7M4P-K2QX`): the text
/// is one, or has one with its dash among other words.
pub fn clean_short(text: &str) -> Option<String> {
    let one = |t: &str| {
        let c: String = t
            .chars()
            .filter(|c| !c.is_whitespace() && !is_dash(*c))
            .map(|c| c.to_ascii_uppercase())
            .collect();
        (c.len() == LEN && c.bytes().all(|b| LETTERS.contains(&b)))
            .then(|| format!("{}-{}", &c[..LEN / 2], &c[LEN / 2..]))
    };
    one(text).or_else(|| {
        text.split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
            .filter(|w| w.chars().nth(LEN / 2).is_some_and(is_dash))
            .find_map(one)
    })
}

fn is_dash(c: char) -> bool {
    matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}')
}

/// The doorbell's key pair (slow: off the async threads).
async fn key_of(code: String) -> Result<SecretKey> {
    tokio::task::spawn_blocking(move || {
        let mut k = blake3::derive_key("krayumi 2026-12 doorbell key", code.as_bytes());
        for _ in 0..SLOW {
            k = *blake3::hash(&k).as_bytes();
        }
        SecretKey::from_bytes(&k)
    })
    .await
    .map_err(err)
}

/// The host's side: where those with the code ring.
pub(crate) async fn hang(key: &[u8; 32], relays: &Relays) -> Result<Endpoint> {
    let secret = key_of(code_of(key)).await?;
    bind(secret, relays, ALPN, true).await
}

/// Hand `invite` to everyone who rings, until the doorbell is closed.
pub(crate) async fn answer(bell: Endpoint, invite: Invite) {
    let invite = invite.encode();
    while let Some(incoming) = bell.accept().await {
        let invite = invite.clone();
        tokio::spawn(async move {
            let give = async {
                let conn = incoming.await.map_err(err)?;
                let mut send = conn.open_uni().await.map_err(err)?;
                send.write_all(invite.as_bytes()).await.map_err(err)?;
                send.finish().map_err(err)?;
                // (it hangs up once it has read it)
                conn.closed().await;
                Ok::<_, Error>(())
            };
            let _ = tokio::time::timeout(TRY, give).await;
        });
    }
}

/// The invite behind a short code.
pub(crate) async fn ring(code: &str, relays: &Relays) -> Result<Invite> {
    let code = clean_short(code).ok_or_else(|| Error("That isn't an invite code.".into()))?;
    if *relays == Relays::Off {
        return Err(Error(
            "Short codes need the internet: ask for the long code instead.".into(),
        ));
    }
    let to = key_of(code.clone()).await?.public();
    let me = bind(SecretKey::generate(), relays, ALPN, true).await?;
    let until = tokio::time::Instant::now() + RING;
    let mut got = None;
    while got.is_none() && tokio::time::Instant::now() < until {
        match tokio::time::timeout(TRY, ask(&me, to)).await {
            Ok(Ok(i)) if code_of(&i.key) == code => got = Some(i),
            _ => tokio::time::sleep(Duration::from_millis(700)).await,
        }
    }
    // (its goodbyes take a moment: nobody waits for them)
    tokio::spawn(async move { me.close().await });
    got.ok_or_else(|| {
        Error(
            "No one answers at that code. Check it’s typed right, that whoever sent it is still \
             in the session, and that you’re online."
                .into(),
        )
    })
}

async fn ask(me: &Endpoint, to: EndpointId) -> Result<Invite> {
    let conn: Connection = me.connect(to, ALPN).await.map_err(err)?;
    let mut recv = conn.accept_uni().await.map_err(err)?;
    let b = recv.read_to_end(MAX_INVITE).await.map_err(err)?;
    conn.close(0u32.into(), b"thanks");
    Invite::decode(std::str::from_utf8(&b).map_err(err)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_short_and_always_the_same_for_a_project() {
        let code = code_of(&[7; 32]);
        assert_eq!(code, code_of(&[7; 32]));
        assert_ne!(code, code_of(&[8; 32]));
        assert_eq!(code.len(), 9);
        assert_eq!(clean_short(&code).as_deref(), Some(code.as_str()));
    }

    #[test]
    fn codes_are_read_however_theyre_typed() {
        let is = |t: &str| assert_eq!(clean_short(t).as_deref(), Some("7M4P-K2QX"), "{t}");
        is("7M4P-K2QX");
        is("7m4pk2qx");
        is("  7m4p k2qx\n");
        is("7M4P\u{2013}K2QX");
        is("Join me: 7M4P-K2QX, quick!");
        is("(7m4p-k2qx)");
        for t in [
            "",
            "7M4P",
            "7M4P-K2Q",
            "7M4P-K2QXX",
            "7M4P-K2Q0",
            "hello there you",
            "pp1-AbCdEf",
            "kr-abcdefghijklmnopqrstuvwxyz",
            "é7M4P-K2QX9",
        ] {
            assert_eq!(clean_short(t), None, "{t}");
        }
    }
}
