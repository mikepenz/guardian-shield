//! What is asked of the background service, and what is taken from its answers. The caller brings the connection.

use crate::report::{Answer, Known, Malware, Pin};
use serde_json::{Value, json};

/// The control socket reads lines of at most 64 KiB.
const MOST_BYTES: usize = 48 << 10;

/// Asks which of the pins are malware, in as many questions as it takes.
pub fn match_pins<E>(pins: &[Pin], mut ask: impl FnMut(&Value) -> Result<Value, E>) -> Result<Answer, E> {
    let question = |pins: &[Pin]| json!({ "command": "malware", "pins": pins });
    let answer = |v: Value| serde_json::from_value::<Answer>(v).unwrap_or_default();
    // The first question, without pins, is about the data itself.
    let mut all = answer(ask(&question(&[]))?);
    let mut rest = pins;
    while !rest.is_empty() {
        let mut bytes = 0;
        let mut fits = |p: &Pin| {
            bytes += 64 + p.ecosystem.len() + p.package.len() + p.version.len();
            bytes <= MOST_BYTES
        };
        let n = rest.iter().take_while(|p| fits(p)).count().max(1);
        let (now, later) = rest.split_at(n);
        let more = answer(ask(&question(now))?);
        all.malware.extend(more.malware);
        all.revoke_warning = all.revoke_warning.or(more.revoke_warning);
        rest = later;
    }
    Ok(all)
}

/// The malware in the history of the service, from its answer to `vulnerabilities`.
pub fn known(answer: &Value) -> Vec<Known> {
    let all = answer["vulnerabilities"].as_array().into_iter().flatten();
    all.filter(|f| f["malware"] == true)
        .filter_map(|f| {
            let projects = f["projects"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
            Some(Known { malware: serde_json::from_value::<Malware>(f.clone()).ok()?, projects })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_pins_go_in_several_questions() {
        let pins: Vec<Pin> =
            (0..2000).map(|i| Pin { ecosystem: "npm".into(), package: format!("package-{i}"), version: "1.0.0".into() }).collect();
        let mut asked = Vec::new();
        let answer = match_pins(&pins, |q| {
            asked.push(q["pins"].as_array().unwrap().len());
            assert!(q.to_string().len() < 1 << 16);
            let first = q["pins"][0].clone();
            let malware = if first.is_null() {
                json!([])
            } else {
                json!([{ "ecosystem": "npm", "package": first["package"], "version": "1.0.0", "advisory": "MAL-1" }])
            };
            Ok::<_, ()>(json!({ "malware": malware, "records": if first.is_null() { json!(9) } else { Value::Null } }))
        })
        .unwrap();
        assert!(asked.len() > 2 && asked[0] == 0 && asked.iter().sum::<usize>() == 2000, "{asked:?}");
        assert_eq!((answer.records, answer.malware.len()), (Some(9), asked.len() - 1));
    }

    #[test]
    fn only_malware_of_the_history_counts() {
        let found = known(&json!({ "vulnerabilities": [
            { "ecosystem": "npm", "package": "a", "version": "1.0.0", "advisory": "MAL-1", "malware": true, "projects": ["/p"] },
            { "ecosystem": "npm", "package": "b", "version": "1.0.0", "advisory": "GHSA-1", "malware": false, "projects": [] },
        ] }));
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].malware.pin.package.as_str(), found[0].projects.as_slice()), ("a", &["/p".to_owned()][..]));
    }
}
