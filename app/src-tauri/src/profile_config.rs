//! Switches ordinary mods on in the game's own settings file (`user_profile.cfg` or `.dat`).
//!
//! The game rewrites this file while it runs, so restoring puts back only the keys changed here.

use crate::error::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

const KEYS: [&str; 3] = ["modStateList", "modDependencies", "areModsPermitted"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedKeys {
    /// The previous value of every key that was replaced; `None` where the key did not exist.
    keys: Vec<(String, Option<Value>)>,
    /// Mods that were only switched off. The rest of the list belongs to the game.
    #[serde(default)]
    switched_off: Vec<i64>,
}

fn parse(bytes: &[u8]) -> Result<Value> {
    let end = bytes.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    serde_json::from_slice(&bytes[..end]).context(|| "The game's profile file is not readable")
}

fn section(root: &mut Value) -> Result<&mut Map<String, Value>> {
    root.get_mut("UserProfile")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "The game's profile file has an unexpected format".to_string())
}

/// The game ends the file with a zero byte.
fn write(root: &Value, original: &[u8]) -> Result<Vec<u8>> {
    let mut out = serde_json::to_vec(root).context(|| "Cannot write the game's profile")?;
    if original.last() == Some(&0) {
        out.push(0);
    }
    Ok(out)
}

/// Turns on exactly these mods and turns off every other mod the game knows.
pub fn enable_mods(bytes: &[u8], ids: &[i64], known: &[i64]) -> Result<(Vec<u8>, SavedKeys)> {
    let mut root = parse(bytes)?;
    let user = section(&mut root)?;
    let saved = SavedKeys {
        keys: KEYS
            .iter()
            .map(|k| ((*k).to_string(), user.get(*k).cloned()))
            .collect(),
        switched_off: Vec::new(),
    };

    let mut states: Vec<Value> = ids
        .iter()
        .map(|id| json!({ "modId": id, "modState": true }))
        .collect();
    states.extend(
        known
            .iter()
            .filter(|id| !ids.contains(id))
            .map(|id| json!({ "modId": id, "modState": false })),
    );
    user.insert("modStateList".into(), Value::Array(states));
    user.insert("areModsPermitted".into(), json!(1));

    let dependencies = user.entry("modDependencies").or_insert_with(
        || json!({ "SslType": "ModDependencies", "SslValue": { "dependencies": {} } }),
    );
    let list = dependencies
        .pointer_mut("/SslValue/dependencies")
        .and_then(Value::as_object_mut)
        .ok_or("The game's mod list has an unexpected format")?;
    for id in ids {
        list.entry(id.to_string()).or_insert_with(|| json!([]));
    }
    Ok((write(&root, bytes)?, saved))
}

fn mod_states(user: &mut Map<String, Value>) -> impl Iterator<Item = &mut Value> {
    user.get_mut("modStateList")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
}

/// Turns off every mod that was switched on in the game itself. `None` if there is none.
pub fn disable_mods(bytes: &[u8]) -> Result<Option<(Vec<u8>, SavedKeys)>> {
    let mut root = parse(bytes)?;
    let mut switched_off = Vec::new();
    for state in mod_states(section(&mut root)?) {
        if state["modState"] == json!(true) {
            if let Some(id) = state["modId"].as_i64() {
                state["modState"] = json!(false);
                switched_off.push(id);
            }
        }
    }
    if switched_off.is_empty() {
        return Ok(None);
    }
    let saved = SavedKeys {
        keys: Vec::new(),
        switched_off,
    };
    Ok(Some((write(&root, bytes)?, saved)))
}

pub fn restore(bytes: &[u8], saved: &SavedKeys) -> Result<Vec<u8>> {
    let mut root = parse(bytes)?;
    let user = section(&mut root)?;
    for (key, value) in &saved.keys {
        match value {
            Some(value) => {
                user.insert(key.clone(), value.clone());
            }
            // Keeps the order of the remaining keys.
            None => {
                user.shift_remove(key);
            }
        }
    }
    for state in mod_states(user) {
        let id = state["modId"].as_i64();
        if id.is_some_and(|id| saved.switched_off.contains(&id)) {
            state["modState"] = json!(true);
        }
    }
    write(&root, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &[u8] = b"{\"UserProfile\":{\"areModsPermitted\":0,\"saveSlot\":3,\"modDependencies\":{\"SslType\":\"ModDependencies\",\"SslValue\":{\"dependencies\":{\"5\":[]}}},\"zoom\":0.30000001},\"cfg_version\":1}\0";

    #[test]
    fn restores_the_exact_bytes() {
        let (changed, saved) = enable_mods(FILE, &[7, 8], &[5]).unwrap();
        let text = String::from_utf8(changed.clone()).unwrap();
        assert!(text.contains(r#""modStateList":[{"modId":7,"modState":true},{"modId":8,"modState":true},{"modId":5,"modState":false}]"#));
        assert!(text.contains(r#""dependencies":{"5":[],"7":[],"8":[]}"#));
        assert!(text.contains(r#""areModsPermitted":1"#));
        assert!(text.ends_with('\0'));
        assert_eq!(restore(&changed, &saved).unwrap(), FILE);
    }

    #[test]
    fn keeps_what_the_game_changed_meanwhile() {
        let (changed, saved) = enable_mods(FILE, &[7], &[]).unwrap();
        let played = String::from_utf8(changed)
            .unwrap()
            .replace("\"saveSlot\":3", "\"saveSlot\":1");
        let restored = String::from_utf8(restore(played.as_bytes(), &saved).unwrap()).unwrap();
        assert!(restored.contains("\"saveSlot\":1"));
        assert!(!restored.contains("modStateList"));
    }

    #[test]
    fn turns_off_what_the_game_had_on() {
        assert_eq!(disable_mods(FILE).unwrap(), None);
        let (on, _) = enable_mods(FILE, &[7], &[5]).unwrap();
        let (off, saved) = disable_mods(&on).unwrap().unwrap();
        assert!(!String::from_utf8(off.clone())
            .unwrap()
            .contains("\"modState\":true"));
        assert_eq!(restore(&off, &saved).unwrap(), on);

        // In the game, 7 was unsubscribed and 5 switched on.
        let played = String::from_utf8(off)
            .unwrap()
            .replace(r#"{"modId":7,"modState":false},"#, "")
            .replace(
                r#""modId":5,"modState":false"#,
                r#""modId":5,"modState":true"#,
            );
        assert_eq!(
            restore(played.as_bytes(), &saved).unwrap(),
            played.as_bytes()
        );
    }

    #[test]
    fn refuses_a_file_it_does_not_understand() {
        assert!(enable_mods(b"garbage", &[1], &[]).is_err());
        assert!(enable_mods(b"{}", &[1], &[]).is_err());
    }
}
