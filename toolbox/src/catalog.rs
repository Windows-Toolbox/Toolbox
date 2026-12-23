//! "Get programs" (DESIGN.md 9, 15.5): the list of known programs, `programs.json` in this repo, signed with the
//! release key. Loaded only when the list is opened – never on its own. A click on one installs it into
//! `programs\<id>\` next to `Toolbox.exe` with the same code as an update, checked against the key the signed list
//! names for it.

use std::path::{Path, PathBuf};

use kit::manifest::Text;
use kit::{http, i18n, update};
use serde::{Deserialize, Serialize};

/// Where the list lies: the `main` branch of this repo. The signature lies next to it.
pub const URL: &str = "https://raw.githubusercontent.com/Windows-Toolbox/Toolbox/main/programs.json";

/// One program on the list.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Offer {
    pub id: String,
    pub name: Text,
    #[serde(default)]
    pub description: Text,
    /// `owner/name` on GitHub – where its releases are.
    pub repository: String,
    /// The key its releases are signed with (base64, 32 bytes).
    pub update_key: String,
    /// What the program needs, in short words – one badge each. `None`: the list does not say. Added 2026-12-22; an
    /// older Toolbox ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<Vec<Text>>,
    /// Shown, but not to be got yet: it has no public release. Added 2026-12-23; an older Toolbox ignores it, and then
    /// finds no release.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub soon: bool,
}

impl Offer {
    /// What the program needs, in the language shown, one badge each: what the list says – an empty list means nothing –,
    /// else what the Toolbox itself knows (`known.rs`).
    pub fn badges(&self) -> Vec<String> {
        match &self.needs {
            Some(needs) => {
                let language = i18n::language();
                needs.iter().map(|need| need.get(&language).to_string()).filter(|need| !need.trim().is_empty()).collect()
            }
            None => crate::known::needs(&self.id).iter().map(|id| i18n::text(id)).collect(),
        }
    }
}

#[derive(Deserialize)]
struct List {
    programs: Vec<serde_json::Value>,
}

/// The same rule as a manifest's id: it becomes a folder name.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Checks the signature over the list's exact bytes against `key`, then reads it entry by entry: one that this Toolbox
/// cannot read is left out and hides no other. So are entries with an id that could not be a folder.
pub fn parse(json: &[u8], signature: &str, key: &str) -> Result<Vec<Offer>, String> {
    update::verify(json, signature, key).map_err(|e| format!("programs.json: {e}"))?;
    let list: List = serde_json::from_slice(json).map_err(|e| format!("programs.json cannot be read: {e}"))?;
    let offers = list.programs.into_iter().filter_map(|entry| serde_json::from_value::<Offer>(entry).ok());
    Ok(offers.filter(|o| is_id(&o.id) && o.id != crate::library::OWN_ID).collect())
}

/// Loads the list from GitHub and checks it against the key compiled into the Toolbox.
pub fn load() -> Result<Vec<Offer>, String> {
    const LIMIT: usize = 1024 * 1024;
    let fetch = |url: &str| match http::get(url, &[], LIMIT) {
        Ok(answer) if answer.ok() => Ok(answer.body),
        Ok(answer) => Err(format!("{url}: the server answered {}", answer.status)),
        Err(e) => Err(format!("GitHub cannot be reached: {e}")),
    };
    let json = fetch(URL)?;
    let signature = fetch(&format!("{URL}.sig"))?;
    parse(&json, &String::from_utf8_lossy(&signature), update::KEY)
}

/// Where "Get" puts a program: `programs\<id>\` next to `Toolbox.exe`.
pub fn folder(base: &Path, id: &str) -> PathBuf {
    base.join("programs").join(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn only_a_signed_list_is_read() {
        let secret = SigningKey::from_bytes(&[3u8; 32]);
        let key = update::base64_encode(&secret.verifying_key().to_bytes());
        let json = br#"{"programs":[
            {"id":"screen_zones","name":{"de":"Screen Zones","en":"Screen Zones"},"description":"Zones","repository":"Windows-Toolbox/Screen-Zones","update_key":"abc"},
            {"id":"..\\evil","name":"Evil","repository":"x/y","update_key":"abc"},
            {"id":"toolbox","name":"Toolbox","repository":"Windows-Toolbox/Toolbox","update_key":"abc"},
            {"id":"plain","name":"Plain","repository":"o/r","update_key":"abc"}]}"#;
        let signature = update::base64_encode(&secret.sign(json).to_bytes());
        let offers = parse(json, &signature, &key).unwrap();
        assert_eq!(offers.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["screen_zones", "plain"], "no odd ids, not the Toolbox itself");
        assert_eq!((offers[0].name.get("de"), offers[1].description.is_empty()), ("Screen Zones", true));

        let mut changed = json.to_vec();
        changed[20] ^= 1;
        assert!(parse(&changed, &signature, &key).unwrap_err().contains("signature"));
        let other = update::base64_encode(&SigningKey::from_bytes(&[4u8; 32]).verifying_key().to_bytes());
        assert!(parse(json, &signature, &other).is_err());
        assert_eq!(folder(Path::new(r"C:\T"), "screen_zones"), Path::new(r"C:\T\programs\screen_zones"));
    }

    /// An entry of a later format (or a slip) must not take the others with it. The signature comes first all the same.
    #[test]
    fn a_broken_entry_does_not_hide_the_others() {
        let secret = SigningKey::from_bytes(&[3u8; 32]);
        let key = update::base64_encode(&secret.verifying_key().to_bytes());
        let json = br#"{"programs":[
            {"id":"first","name":"First","repository":"o/r","update_key":"abc","later":{"x":1}},
            {"id":"no_key","name":"No key","repository":"o/r"},
            {"id":"odd","name":["Odd"],"repository":null,"update_key":7},
            "no entry at all",
            {"id":"last","name":"Last","repository":"o/r","update_key":"abc"}]}"#;
        let signature = update::base64_encode(&secret.sign(json).to_bytes());
        let offers = parse(json, &signature, &key).unwrap();
        assert_eq!(offers.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["first", "last"]);
        let wrong = update::base64_encode(&SigningKey::from_bytes(&[4u8; 32]).sign(json).to_bytes());
        assert!(parse(json, &wrong, &key).unwrap_err().contains("signature"), "a wrong signature: not one entry is read");

        let no_list = br#"{"programs":{}}"#;
        let signature = update::base64_encode(&secret.sign(no_list).to_bytes());
        assert!(parse(no_list, &signature, &key).unwrap_err().contains("cannot be read"));
    }

    /// Whether the list says nothing about what a program needs, or that it needs nothing, is not the same.
    #[test]
    fn what_a_program_needs_is_optional() {
        let read = |needs: &str| serde_json::from_str::<Offer>(&format!(r#"{{"id":"a","name":"A","repository":"o/r","update_key":"k"{needs}}}"#)).unwrap();
        assert_eq!([read("").needs, read(r#","needs":null"#).needs, read(r#","needs":[]"#).needs], [None, None, Some(vec![])]);
        let needs = read(r#","needs":["Steam",{"de":"braucht Discord","en":"needs Discord"}]"#).needs.unwrap();
        assert_eq!(needs.iter().map(|n| n.get("de")).collect::<Vec<_>>(), ["Steam", "braucht Discord"]);
        assert!(!serde_json::to_string(&read("")).unwrap().contains("needs"), "what is not said is not written");
    }

    #[test]
    fn a_program_that_is_not_released_yet_says_so() {
        let read = |soon: &str| serde_json::from_str::<Offer>(&format!(r#"{{"id":"a","name":"A","repository":"o/r","update_key":"k"{soon}}}"#)).unwrap();
        assert_eq!([read("").soon, read(r#","soon":false"#).soon, read(r#","soon":true"#).soon], [false, false, true]);
        assert!(!serde_json::to_string(&read("")).unwrap().contains("soon"), "what is not said is not written");
    }

    #[test]
    fn the_list_says_what_a_program_needs_else_the_table() {
        i18n::load(include_str!("../assets/i18n.json"));
        i18n::set_language("en");
        let badges = |id: &str, needs: Option<Vec<Text>>| Offer { id: id.into(), name: "A".into(), description: Text::default(), repository: "o/r".into(), update_key: "k".into(), needs, soon: false }.badges();
        let two = |de: &str, en: &str| Text::PerLanguage([("de".to_string(), de.to_string()), ("en".to_string(), en.to_string())].into());
        assert_eq!(badges("steam_shortcuts", None), ["needs Steam"]);
        assert_eq!(badges("discord_plus", None), ["needs Discord on this PC", "has to be set up once, about 3 minutes"]);
        assert!(badges("cube_game", None).is_empty() && badges("something_new", None).is_empty());
        // The list wins, also when it says that nothing is needed any more, and for a program the table does not know.
        assert_eq!(badges("discord_plus", Some(vec![two("braucht Ruhe", "needs quiet")])), ["needs quiet"]);
        assert!(badges("discord_plus", Some(vec![])).is_empty());
        assert_eq!(badges("something_new", Some(vec!["Java".into(), two("ein Mikrofon", "a microphone")])), ["Java", "a microphone"]);
        assert_eq!(badges("something_new", Some(vec!["".into(), " ".into(), "Java".into()])), ["Java"], "no badge without words");
    }

    /// The list in this repo is what the Toolbox will load: it must be signed with the key compiled in, and name
    /// only programs whose releases that key checks.
    #[test]
    fn the_list_in_this_repo_is_signed() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let json = std::fs::read(root.join("programs.json")).unwrap();
        let signature = std::fs::read_to_string(root.join("programs.json.sig")).expect("programs.json.sig – run: cargo run -p sign -- file programs.json");
        let offers = parse(&json, &signature, update::KEY).expect("programs.json changed after it was signed – sign it again");
        assert!(!offers.is_empty());
        for o in &offers {
            assert_eq!(o.update_key, update::KEY, "{}: kit programs are signed with the kit's key", o.id);
        }
    }
}
