//! Combine the two public contributor lists. Account IDs survive renames,
//! and sorting ties by login makes the compiled order independent of paging.

use serde::Deserialize;
use std::{cmp::Reverse, collections::BTreeMap};

#[derive(Deserialize)]
pub struct Account {
    pub id: u64,
    pub login: String,
    pub contributions: u64,
    #[serde(rename = "type")]
    pub kind: String,
}

pub fn combine(accounts: impl IntoIterator<Item = Account>) -> Vec<(u64, String)> {
    let mut users = BTreeMap::new();
    for user in accounts {
        if user.kind == "User" && !user.login.contains("dependabot") {
            let (_, count) = users.entry(user.id).or_insert((user.login, 0));
            *count += user.contributions;
        }
    }
    let mut users: Vec<_> = users.into_iter().collect();
    users.sort_by(|(_, (a, x)), (_, (b, y))| (Reverse(x), a).cmp(&(Reverse(y), b)));
    users
        .into_iter()
        .map(|(id, (login, _))| (id, login))
        .collect()
}
