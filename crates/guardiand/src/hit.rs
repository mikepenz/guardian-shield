//! "Am I hit?", the part of the service: which of the versions that the person's own programs found on the Mac are
//! malware. The service never reads a file of the person, and it keeps nothing of what it is asked here.

use crate::app::revoke;
use guardian_core::Store;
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

#[cfg(test)]
mod tests {
    use super::*;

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
