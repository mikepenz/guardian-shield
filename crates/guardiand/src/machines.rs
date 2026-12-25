//! Virtual machines of other programs, such as Tart's, have networks that look like those of containers. They run a
//! system of their own, without our certificate, so they are left alone. This rule says which networks are theirs.
//!
//! In doubt a network counts as one of containers: then its downloads fail, instead of going past the check.

use crate::{
    containers::{Network, as_person, console},
    process,
};
use serde_json::Value;
use std::{net::Ipv4Addr, time::Duration};

/// State: how many such networks there are now. Empty for none.
pub const STATE: &str = "other_machines";
/// A new network of containers is on the list before its first container runs. This leaves it more time.
const SETTLE: Duration = Duration::from_secs(3);
const ANSWER: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq)]
pub struct Judged {
    pub others: Vec<Network>,
    /// Whether it may turn out differently later, without a change of the networks.
    pub open: bool,
}

/// Which of the networks `seen` belong to other virtual machines.
pub async fn judge(seen: Vec<Network>) -> Judged {
    tokio::time::sleep(SETTLE).await;
    let known = list().await;
    let running = tokio::task::block_in_place(programs);
    sort(&seen, known.as_deref(), &running, console())
}

fn sort(seen: &[Network], known: Option<&[Network]>, running: &[u32], person: Option<u32>) -> Judged {
    // Only the person at the Mac is asked for the list, and it holds no networks of others.
    let strangers = running.iter().any(|uid| Some(*uid) != person);
    let others: Vec<_> = match known {
        _ if strangers => Vec::new(),
        Some(known) => seen.iter().filter(|s| !known.iter().any(|k| k.overlaps(s))).cloned().collect(),
        // Without any program of the container service there are no containers.
        None if running.is_empty() => seen.to_vec(),
        None => Vec::new(),
    };
    Judged { open: !others.is_empty() || strangers || known.is_none(), others }
}

/// Who runs programs of the container service: `container-apiserver`, `container-runtime-linux` and so on.
fn programs() -> Vec<u32> {
    let is_one = |pid: &i32| process::path(*pid).is_some_and(|p| p.rsplit('/').next().is_some_and(|n| n.starts_with("container-")));
    // One that just ended has no owner any more.
    process::all().into_iter().filter(is_one).filter_map(process::user).collect()
}

/// The networks of containers, by the container service itself. `None` if it does not say, or not in a way we know.
async fn list() -> Option<Vec<Network>> {
    let mut command = tokio::process::Command::from(as_person(&["network", "ls", "--format", "json"])?);
    let out = tokio::time::timeout(ANSWER, command.kill_on_drop(true).output()).await.ok()?.ok()?;
    out.status.success().then(|| read(&serde_json::from_slice(&out.stdout).ok()?)).flatten()
}

fn read(list: &Value) -> Option<Vec<Network>> {
    let all: Option<Vec<_>> = list.as_array()?.iter().map(|n| subnet(n["status"]["ipv4Subnet"].as_str()?)).collect();
    // There is always the one that the service makes for itself.
    all.filter(|a| !a.is_empty())
}

fn subnet(text: &str) -> Option<Network> {
    let (address, bits) = text.split_once('/')?;
    let bits = bits.parse().ok().filter(|b| (1..=32).contains(b))?;
    Some(Network::new(address.parse::<Ipv4Addr>().ok()?, bits))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn nets(all: &[&str]) -> Vec<Network> {
        all.iter().map(|n| subnet(n).unwrap()).collect()
    }

    #[test]
    fn only_networks_that_are_surely_not_of_containers_are_left_alone() {
        let seen = nets(&["192.168.64.1/24", "192.168.65.1/24"]);
        let known = nets(&["192.168.64.0/24"]);
        let of = |known: Option<&[Network]>, running: &[u32]| sort(&seen, known, running, Some(501));
        assert_eq!(of(Some(&known), &[501, 501]), Judged { others: nets(&["192.168.65.1/24"]), open: true });
        // A wider network holds both.
        assert_eq!(of(Some(&nets(&["192.168.0.0/16"])), &[501]), Judged { others: vec![], open: false });
        // The service does not answer, but runs.
        assert_eq!(of(None, &[501]), Judged { others: vec![], open: true });
        // It is not there at all.
        assert_eq!(of(None, &[]), Judged { others: seen.clone(), open: true });
        // Someone else on this Mac has containers too.
        assert_eq!(of(Some(&known), &[501, 502]), Judged { others: vec![], open: true });
    }

    #[test]
    fn a_list_that_is_not_understood_tells_nothing() {
        let one = |subnet: Value| json!([{ "id": "default", "status": { "ipv4Subnet": subnet } }]);
        assert_eq!(read(&one("192.168.64.0/24".into())), Some(nets(&["192.168.64.0/24"])));
        for bad in [json!([]), json!({}), one(Value::Null), one("192.168.64.0".into()), one("192.168.64.0/0".into()), one("x/24".into())] {
            assert_eq!(read(&bad), None, "{bad}");
        }
        let mut two = one("192.168.64.0/24".into());
        two.as_array_mut().unwrap().push(json!({ "id": "new" }));
        assert_eq!(read(&two), None, "one of them has no address yet");
    }

    /// Needs Apple's `container`, with a second network that has a container.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "asks the container service"]
    async fn knows_the_networks_of_this_mac() {
        let known = list().await.unwrap();
        println!("{known:?} {:?}", programs());
        let mut seen = known.clone();
        seen.extend(nets(&["10.231.77.1/24"]));
        assert_eq!(judge(seen).await.others, nets(&["10.231.77.1/24"]));
        let there = crate::containers::current();
        assert!(!there.is_empty(), "no container runs");
        assert_eq!(judge(there).await.others, []);
    }
}
