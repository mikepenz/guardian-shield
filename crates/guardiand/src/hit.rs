//! "Am I hit?", the part of the service: which of the versions that the person's own programs found on the Mac are
//! malware. The service never reads a file of the person, and it keeps nothing of what it is asked here.

use crate::app::revoke;
use guardian_core::{Store, store::Cause};
use guardian_proxy::Error;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Debug)]
pub struct Pin {
    ecosystem: String,
    package: String,
    version: String,
}

/// Without pins, how many reports of malware there are and how old they are, so that an answer can say what it rests on.
pub fn malware(store: &Store, pins: &[Pin]) -> Result<Value, Error> {
    if pins.is_empty() {
        let data_from = store.state("osv_checked")?.and_then(|t| t.parse::<i64>().ok());
        return Ok(json!({ "malware": [], "records": store.malware_records()?, "data_from": data_from }));
    }
    let asked: Vec<_> = pins.iter().map(|p| (p.ecosystem.as_str(), p.package.as_str(), p.version.as_str())).collect();
    let found: Vec<_> = store
        .malware_among(&asked)?
        .into_iter()
        .map(|(i, advisory)| {
            let (ecosystem, package, version) = asked[i];
            json!({ "ecosystem": ecosystem, "package": package, "version": version, "advisory": advisory })
        })
        .collect();
    // A copy that came around the service is not in its history, so the warning goes with what is found here too.
    let warning = revoke::warning(store, !found.is_empty(), guardian_proxy::now())?;
    Ok(json!({ "malware": found, "revoke_warning": warning }))
}

/// Notes that malware may be on this Mac, with what said so.
pub fn open(store: &Store, causes: Vec<Cause>, now: i64) -> Result<Value, Error> {
    // They are shown in the app, so only what looks like a name is taken.
    let name = |t: &String| !t.is_empty() && t.len() <= 214 && !t.chars().any(char::is_control);
    let plausible = |c: &Cause| match c {
        Cause::Package { ecosystem, package, version, advisory } => {
            guardian_registry::by_id(ecosystem).is_some() && [package, version, advisory].into_iter().all(name)
        }
        Cause::Trace { trace } => name(trace),
        Cause::Said => true,
    };
    if causes.is_empty() || !causes.iter().all(plausible) {
        return Err("This says nothing about malware.".into());
    }
    store.open_incident(&causes, now)?;
    Ok(json!({ "ok": true }))
}

pub fn close(store: &Store, id: i64, now: i64) -> Result<Value, Error> {
    if !store.close_incident(id, now)? {
        return Err("This is closed already.".into());
    }
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_incident_takes_only_names() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let package = |ecosystem: &str, package: &str| Cause::Package {
            ecosystem: ecosystem.into(),
            package: package.into(),
            version: "1".into(),
            advisory: "MAL-1".into(),
        };
        for bad in [vec![], vec![package("no-such", "a")], vec![package("npm", "a\nb")], vec![Cause::Trace { trace: "x".repeat(300) }]] {
            assert!(open(&store, bad, 1).is_err());
        }
        assert!(store.incident().unwrap().is_none());
        open(&store, vec![Cause::Said, package("npm", "a")], 1).unwrap();
        let id = store.incident().unwrap().unwrap().id;
        assert!(revoke::warning(&store, false, 1).unwrap().is_some());
        close(&store, id, 2).unwrap();
        assert!(close(&store, id, 3).is_err() && revoke::warning(&store, false, 2).unwrap().is_none());
    }

    #[test]
    fn says_which_of_the_versions_are_malware() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let record = |id: &str, ecosystem: &str, name: &str| {
            let body =
                format!(r#"{{"id":"{id}","affected":[{{"package":{{"ecosystem":"{ecosystem}","name":"{name}"}},"versions":["1.0.0"]}}]}}"#);
            guardian_core::advisory::parse(body.as_bytes()).unwrap()
        };
        store
            .update_advisories(&[record("MAL-1", "npm", "bad"), record("MAL-2", "PyPI", "bad-py"), record("GHSA-1", "npm", "weak")])
            .unwrap();
        let pin = |ecosystem: &str, package: &str, version: &str| Pin {
            ecosystem: ecosystem.into(),
            package: package.into(),
            version: version.into(),
        };
        let asked = [
            pin("npm", "bad", "1.0.0"),
            pin("npm", "bad", "1.0.1"),
            pin("npm", "weak", "1.0.0"),
            // Written another way than the registry does.
            pin("pypi", "Bad_Py", "1.0.0"),
            pin("no-such", "bad", "1.0.0"),
        ];
        let told = malware(&store, &asked).unwrap();
        assert_eq!(
            told["malware"],
            json!([
                { "ecosystem": "npm", "package": "bad", "version": "1.0.0", "advisory": "MAL-1" },
                { "ecosystem": "pypi", "package": "Bad_Py", "version": "1.0.0", "advisory": "MAL-2" },
            ])
        );
        assert!(told["revoke_warning"].as_str().unwrap().starts_with("Revoke tokens"));
        assert!(malware(&store, &asked[1..3]).unwrap()["revoke_warning"].is_null());
        assert_eq!(malware(&store, &[]).unwrap()["records"], 2);
        // Nothing of the question stays.
        assert!(store.findings(None).unwrap().is_empty());
    }
}
