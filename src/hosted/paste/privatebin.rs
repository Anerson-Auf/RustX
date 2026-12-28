use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::{
    aead, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use std::num::NonZeroU32;

const DEFAULT: &str = "https://privatebin.net/";
const EXPIRY: [&str; 8] = ["M5", "M10", "H1", "D1", "W1", "M1", "Y1", "N"];
const TTL: [&str; 8] = [
    "5min", "10min", "1hour", "1day", "1week", "1month", "1year", "never",
];
const FORMATS: [&str; 3] = ["PlainText", "SyntaxHighlighting", "Markdown"];
const BASE58: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

fn set(v: &Value, key: &str) -> bool {
    v[key].as_str().is_some_and(|s| !s.is_empty())
}
pub(super) fn configured(v: &Value) -> bool {
    v.is_object()
        && (v["CustomUrl"]
            .as_str()
            .is_some_and(|url| !url.is_empty() && url != DEFAULT)
            || ["Username", "Password", "PastePassword"]
                .iter()
                .any(|key| set(v, key))
            || v["BurnAfterReading"] == true
            || option(&v["Expiration"], &EXPIRY, "W1") != "W1"
            || option(&v["Format"], &FORMATS, "PlainText") != "PlainText")
}
pub(super) fn settings(v: &Value) -> Value {
    json!({
        "Server":v["CustomUrl"].as_str().unwrap_or(DEFAULT),
        "Expiration":option(&v["Expiration"],&EXPIRY,"W1"),
        "Format":option(&v["Format"],&FORMATS,"PlainText"),
        "BurnAfterReading":v["BurnAfterReading"]==true,
        "RequireUser":set(v,"Username")||set(v,"Password"),
        "RequirePassword":set(v,"PastePassword"),
        "Username":credential(&v["Username"]),
        "Password":credential(&v["Password"]),
        "SharePassword":credential(&v["PastePassword"])
    })
}
pub(super) fn template(p: &Profile) -> Profile {
    let mut clean = PasteHost::PrivateBin.profile(&Value::Null);
    for key in [
        "Name",
        "Server",
        "Expiration",
        "Format",
        "BurnAfterReading",
        "RequireUser",
        "RequirePassword",
    ] {
        if let Some(value) = p.0.get(key) {
            clean.0[key] = value.clone();
        }
    }
    clean
}
pub(super) fn endpoint(p: &Profile) -> Result<Url> {
    let url = web(p.field("Server"))?;
    ensure!(
        url.scheme() == "https" && url.query().is_none() && url.as_str().len() <= 4000,
        bad_url()
    );
    for key in ["RequireUser", "RequirePassword", "BurnAfterReading"] {
        ensure!(p.0.get(key).is_none_or(Value::is_boolean), bad_url());
    }
    Ok(url)
}
pub(super) fn missing(p: &Profile) -> Option<&'static str> {
    if p.0["RequireUser"] == true
        && (credential(&p.0["Username"]).trim().is_empty()
            || credential(&p.0["Password"]).is_empty())
    {
        return Some(tr!(
            "Enter server credentials",
            "Укажите логин и пароль сервера"
        ));
    }
    if p.0["RequirePassword"] == true && credential(&p.0["SharePassword"]).is_empty() {
        return Some(tr!("Enter the paste password", "Введите пароль к тексту"));
    }
    None
}
pub(super) fn check(p: &Profile) -> Result<()> {
    ensure!(
        EXPIRY.contains(&p.field("Expiration")) && FORMATS.contains(&p.field("Format")),
        tr!(
            "Choose a format and expiry",
            "Укажите формат и срок хранения"
        )
    );
    ensure!(
        !p.field("Username").contains(':'),
        tr!("Check the username", "Проверьте логин")
    );
    if let Some(reason) = missing(p) {
        anyhow::bail!(reason);
    }
    Ok(())
}

// The URL fragment is a fixed 32-byte value encoded with the Bitcoin alphabet.
// Leading zero bytes are significant to browsers opening the paste.
fn fragment(key: &[u8; 32]) -> String {
    let mut digits = [0u8; 44];
    let zeros = key.iter().take_while(|&&b| b == 0).count();
    let mut used = 0;
    for &byte in &key[zeros..] {
        let mut carry = u32::from(byte);
        for d in &mut digits[..used] {
            carry += u32::from(*d) * 256;
            *d = (carry % 58) as u8;
            carry /= 58;
        }
        while carry != 0 {
            digits[used] = (carry % 58) as u8;
            used += 1;
            carry /= 58;
        }
    }
    let mut encoded = "1".repeat(zeros);
    encoded.extend(
        digits[..used]
            .iter()
            .rev()
            .map(|&i| BASE58[i as usize] as char),
    );
    encoded
}
fn paste_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|c| c.is_ascii_hexdigit())
}
pub(super) fn recipient(url: &Url) -> bool {
    url.query().is_some_and(paste_id)
        && url.fragment().is_some_and(|f| {
            let token = f.split('&').next().unwrap_or_default();
            let key = token.strip_prefix('-').unwrap_or(token);
            (32..=44).contains(&key.len()) && key.bytes().all(|b| BASE58.contains(&b))
        })
}
fn error() -> &'static str {
    tr!(
        "Could not encrypt this paste",
        "Не удалось зашифровать текст"
    )
}

// https://github.com/PrivateBin/PrivateBin/wiki/Encryption-format
// The service receives the authenticated metadata and ciphertext. The fragment
// stays local until a successful response supplies the paste ID.
fn encrypt(
    p: &Profile,
    text: &str,
    seed: &[u8; 32],
    nonce: [u8; 12],
    salt: [u8; 8],
) -> Result<Value> {
    let mut input = seed.to_vec();
    if p.0["RequirePassword"] == true {
        input.extend_from_slice(secret(p, "SharePassword")?.as_bytes());
    }
    let rounds = NonZeroU32::new(100_000).unwrap();
    let mut key = [0; 32];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, rounds, &salt, &input, &mut key);
    let key =
        aead::UnboundKey::new(&aead::AES_256_GCM, &key).map_err(|_| anyhow::anyhow!(error()))?;
    let ttl = EXPIRY
        .iter()
        .position(|s| *s == p.field("Expiration"))
        .context(bad_url())?;
    let adata = json!([
        [
            STANDARD.encode(nonce),
            STANDARD.encode(salt),
            rounds.get(),
            256,
            128,
            "aes",
            "gcm",
            "none"
        ],
        p.field("Format").to_ascii_lowercase(),
        0,
        u8::from(p.0["BurnAfterReading"] == true)
    ]);
    let aad = serde_json::to_vec(&adata)?;
    let mut data = serde_json::to_vec(&json!({"paste":text}))?;
    aead::LessSafeKey::new(key)
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(aad),
            &mut data,
        )
        .map_err(|_| anyhow::anyhow!(error()))?;
    Ok(json!({"v":2,"meta":{"expire":TTL[ttl]},"adata":adata,"ct":STANDARD.encode(data)}))
}
fn result(mut base: Url, reply: &Value, seed: &[u8; 32], burn: bool) -> Result<Url> {
    ensure!(reply["status"] == 0, bad_reply());
    let id = crate::upload::after_upload(|| {
        reply["id"]
            .as_str()
            .filter(|s| paste_id(s))
            .context(bad_reply())
    })?;
    base.set_query(Some(id));
    let mut key = fragment(seed);
    // PrivateBin asks for confirmation before reading a link with this prefix.
    if burn {
        key.insert(0, '-');
    }
    base.set_fragment(Some(&key));
    Ok(base)
}
pub(super) fn send(client: &Client, p: &Profile, base: Url, text: &str) -> Result<Url> {
    check(p)?;
    let rng = SystemRandom::new();
    let mut seed = [0; 32];
    let mut nonce = [0; 12];
    let mut salt = [0; 8];
    for bytes in [&mut seed[..], &mut nonce[..], &mut salt[..]] {
        rng.fill(bytes).map_err(|_| anyhow::anyhow!(error()))?;
    }
    let payload = encrypt(p, text, &seed, nonce, salt)?;
    let mut req = client
        .post(base.clone())
        .header("X-Requested-With", "JSONHttpRequest")
        .json(&payload);
    if p.0["RequireUser"] == true {
        req = req.basic_auth(secret(p, "Username")?, Some(secret(p, "Password")?));
    }
    let reply = json_response(req)?;
    result(base, &reply, &seed, p.0["BurnAfterReading"] == true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v2_request_matches_dotnet_aes_gcm_and_keeps_keys_local() {
        let mut profile=PasteHost::PrivateBin.profile(&json!({"PrivateBinSettings":{"BurnAfterReading":true,"Format":2,"PastePassword":"Test 😀","CustomUrl":"https://example.org/paste/"}}));
        let seed = std::array::from_fn(|i| i as u8);
        let packet = encrypt(
            &profile,
            "Hello 🪁",
            &seed,
            std::array::from_fn(|i| 50 + i as u8),
            std::array::from_fn(|i| 40 + i as u8),
        )
        .unwrap();
        assert_eq!(
            packet["ct"],
            "DoodL1n75RcieQP5qn9ngrskuXDTtFiwlG4dxucoArnp4JFAurI="
        );
        assert_eq!(packet["meta"]["expire"], "1week");
        let answer = json!({"status":0,"id":"ab34567890123456","url":"https://other.invalid/?anything","deletetoken":"secret"});
        let link = result(endpoint(&profile).unwrap(), &answer, &seed, false).unwrap();
        assert_eq!(
            link.as_str(),
            "https://example.org/paste/?ab34567890123456#1thX6LZfHDZZKUs92febYZhYRcXddmzfzF2NvTkPNE"
        );
        assert!(PasteHost::private_link(link.as_str()));
        let burn = result(endpoint(&profile).unwrap(), &answer, &seed, true).unwrap();
        assert_eq!(burn.as_str(), link.as_str().replace('#', "#-"));
        assert!(PasteHost::private_link(burn.as_str()));
        assert!(PasteHost::contains_private_link(&format!(
            "See [note]({burn})."
        )));
        assert!(
            result(
                endpoint(&profile).unwrap(),
                &json!({"status":0}),
                &seed,
                false
            )
            .unwrap_err()
            .is::<crate::upload::MissingLink>()
        );
        assert!(!packet.to_string().contains(link.fragment().unwrap()));
        assert!(!template(&profile).json().contains("Test 😀"));
        assert!(missing(&template(&profile)).is_some());
        for url in [
            "http://example.org",
            "https://example.org/?key=a",
            "https://example.org/#abc",
        ] {
            profile.0["Server"] = url.into();
            assert!(endpoint(&profile).is_err());
        }
    }
    #[test]
    fn an_unreadable_password_does_not_make_a_public_paste() {
        let raw = json!({"PrivateBinSettings":{"Password":"$DPAPIEncrypted$test","Username":"example","PastePassword":"$DPAPIEncrypted$test","Expiration":1}});
        let mut p = PasteHost::PrivateBin.profile(&raw);
        assert!(missing(&p).is_some());
        assert_eq!(p.field("Expiration"), "M10");
        assert!(!p.json().contains("DPAPI"));
        p.0["Password"] = "fixed".into();
        assert!(check(&p).is_err());
        p.0["SharePassword"] = "replaced".into();
        check(&p).unwrap();
        for bad in [
            json!({"status":1,"id":"0123456789abcdef"}),
            json!({"status":0,"id":"abc#other"}),
        ] {
            assert!(result(endpoint(&p).unwrap(), &bad, &[1; 32], false).is_err());
        }
        assert!(!configured(
            &json!({"Expiration":4,"CustomUrl":DEFAULT,"Format":0,"BurnAfterReading":false})
        ));
    }
}
