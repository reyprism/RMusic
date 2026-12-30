//! The displayed order is also the traversal order. Keep the original order
//! separately so switching off shuffle does not lose a playlist's sequence.
use crate::model::{atomic, hash, Track};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

#[derive(Default, Serialize, Deserialize)]
pub struct Queue {
    pub ids: Vec<String>,
    original: Option<Vec<String>>,
    pub automatic: bool,
    #[serde(skip)]
    previous: Vec<String>,
    #[serde(skip)]
    forward: Vec<String>,
}

#[derive(Deserialize)]
struct Snapshot {
    queue: Queue,
    remote: Vec<Track>,
}

fn insert(ids: &mut Vec<String>, id: &str, after: Option<&str>) {
    ids.retain(|k| k != id);
    let at = after.map_or(ids.len(), |key| {
        ids.iter().position(|k| k == key).map_or(0, |i| i + 1)
    });
    ids.insert(at, id.to_owned());
}

impl Queue {
    pub fn new(mut ids: Vec<String>, automatic: bool, shuffle: bool, current: &str) -> Self {
        let mut seen = HashSet::new();
        ids.retain(|id| seen.insert(id.clone()));
        let mut queue = Self {
            ids,
            automatic,
            ..Default::default()
        };
        queue.shuffle(shuffle, current);
        queue
    }
    pub fn load(root: &Path, scope: &str, rows: &mut HashMap<String, Track>) -> Option<Self> {
        let Snapshot { mut queue, remote } =
            serde_json::from_slice(&fs::read(root.join("queue.json")).ok()?).ok()?;
        for t in remote {
            if !t.local()
                && !scope.is_empty()
                && t.scope == scope
                && !t.guid.is_empty()
                && t.id == format!("nas:{}", hash(&format!("{scope}/{}", t.guid)))
            {
                rows.entry(t.id.clone()).or_insert(t);
            }
        }
        queue.retain(|id| rows.contains_key(id));
        Some(queue)
    }
    pub fn save(&self, root: &Path, rows: &HashMap<String, Track>) -> Result<()> {
        // No file paths, URLs or session credentials in this snapshot. Local
        // IDs can only be restored through the independently loaded library.
        let remote = self
            .ids
            .iter()
            .filter_map(|id| rows.get(id))
            .filter(|t| !t.local())
            .collect::<Vec<_>>();
        #[derive(Serialize)]
        struct Data<'a> {
            queue: &'a Queue,
            remote: Vec<&'a Track>,
        }
        atomic(
            &root.join("queue.json"),
            &Data {
                queue: self,
                remote,
            },
        )
    }
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        let mut seen = HashSet::new();
        self.ids.retain(|id| keep(id) && seen.insert(id.clone()));
        if let Some(order) = &mut self.original {
            order.retain(|id| seen.remove(id));
            if !seen.is_empty() {
                *order = self.ids.clone()
            }
        }
        self.clear_rounds();
    }
    fn clear_rounds(&mut self) {
        self.previous.clear();
        self.forward.clear();
    }
    pub fn shuffle(&mut self, enabled: bool, current: &str) {
        if enabled == self.original.is_some() {
            return;
        }
        self.clear_rounds();
        if enabled {
            self.original = Some(self.ids.clone());
            fastrand::shuffle(&mut self.ids);
            if let Some(index) = self.ids.iter().position(|id| id == current) {
                self.ids.swap(0, index)
            }
        } else if let Some(order) = self.original.take() {
            self.ids = order;
        }
    }
    pub fn edit(&mut self, op: &str, id: &str, index: usize, current: &str) -> Result<()> {
        match op {
            "next" | "append" => {
                ensure!(
                    id != current,
                    crate::i18n::tr("这首歌正在播放", "This song is playing")
                );
                let after = (op == "next").then_some(current);
                insert(&mut self.ids, id, after);
                if let Some(order) = &mut self.original {
                    insert(order, id, after)
                }
            }
            "move" => {
                ensure!(
                    index < self.ids.len(),
                    crate::i18n::tr("队列位置已改变", "Queue position has changed")
                );
                let from = self.ids.iter().position(|k| k == id).ok_or_else(|| {
                    anyhow::anyhow!(crate::i18n::tr("歌曲已移出队列", "Song removed from queue"))
                })?;
                let track = self.ids.remove(from);
                self.ids.insert(index, track);
            }
            "remove" => self.retain(|k| k != id),
            "clear" => self.retain(|_| false),
            _ => anyhow::bail!(crate::i18n::tr("未知队列操作", "Unknown queue action")),
        }
        self.automatic = false;
        self.clear_rounds();
        Ok(())
    }
    // Return the first playable entry and whether a new shuffle round began.
    // Retain both sides of the boundary so Previous/Next can undo each other.
    pub fn step(
        &mut self,
        current: &str,
        back: bool,
        playable: impl Fn(&str) -> bool,
    ) -> Option<(String, bool)> {
        let n = self.ids.len();
        let cursor = self.ids.iter().position(|id| id == current);
        let start = cursor.map_or(if back { n } else { 0 }, |i| if back { i } else { i + 1 });
        let find = |ids: &[String], start: usize, skip_current: bool| {
            let len = if back { start } else { ids.len() - start };
            (0..len)
                .map(|offset| {
                    &ids[if back {
                        start - 1 - offset
                    } else {
                        start + offset
                    }]
                })
                .find(|id| (!skip_current || id.as_str() != current) && playable(id))
                .cloned()
        };
        if let Some(id) = find(&self.ids, start, false) {
            return Some((id, false));
        }
        let wrap = if back { n } else { 0 };
        if self.original.is_none() || n < 2 {
            return find(&self.ids, wrap, false).map(|id| (id, false));
        }
        let (from, to) = if back {
            (&mut self.previous, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.previous)
        };
        let mut round = if from.is_empty() {
            let mut ids = self.ids.clone();
            fastrand::shuffle(&mut ids);
            ids
        } else {
            std::mem::take(from)
        };
        let Some(id) = find(&round, wrap, true) else {
            return find(&self.ids, wrap, false).map(|id| (id, false));
        };
        let index = round.iter().position(|k| *k == id).unwrap();
        round.swap(index, if back { n - 1 } else { 0 });
        *to = std::mem::replace(&mut self.ids, round);
        Some((id, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids() -> Vec<String> {
        ["a", "b", "c", "d"].map(String::from).into()
    }

    #[test]
    fn shuffle_visits_each_song_then_can_reverse_across_the_boundary() {
        let mut q = Queue::new(ids(), false, true, "b");
        let mut played = vec!["b".to_string()];
        for _ in 0..4 {
            let (next, _) = q.step(played.last().unwrap(), false, |_| true).unwrap();
            assert_ne!(next, *played.last().unwrap());
            played.push(next);
        }
        assert_eq!(played[..4].iter().collect::<HashSet<_>>().len(), 4);
        assert_eq!(q.step(&played[4], true, |_| true).unwrap().0, played[3]);
        assert_eq!(q.step(&played[3], false, |_| true).unwrap().0, played[4]);
        q.shuffle(false, "");
        assert_eq!(q.ids, ids());
    }
    #[test]
    fn snapshot_keeps_order_and_only_restores_this_account() {
        let dir = tempfile::tempdir().unwrap();
        let cloud = crate::fn_api::track(&serde_json::json!({"guid":"song"}), "account").unwrap();
        let id = cloud.id.clone();
        let mut queue = Queue::new(vec![id.clone(), id.clone()], false, true, &id);
        queue
            .save(dir.path(), &HashMap::from([(id.clone(), cloud)]))
            .unwrap();
        let mut rows = HashMap::new();
        assert!(Queue::load(dir.path(), "another", &mut rows)
            .unwrap()
            .ids
            .is_empty());
        assert!(rows.is_empty());
        assert_eq!(
            Queue::load(dir.path(), "account", &mut rows).unwrap().ids,
            vec![id]
        );
        queue.edit("clear", "", 0, "").unwrap();
        queue.save(dir.path(), &rows).unwrap();
        let restored = Queue::load(dir.path(), "account", &mut rows).unwrap();
        assert!(!restored.automatic && restored.ids.is_empty());
    }
    #[test]
    fn editing_and_offline_skip() {
        let mut q = Queue::new(ids(), true, true, "b");
        q.edit("next", "d", 0, "b").unwrap();
        assert_eq!(q.step("b", false, |_| true).unwrap().0, "d");
        q.edit("append", "d", 0, "b").unwrap();
        q.edit("move", "d", 1, "b").unwrap();
        assert_eq!(q.ids[1], "d");
        assert_eq!(q.ids.len(), 4);
        assert!(q.step("b", false, |_| false).is_none());
        q.edit("remove", "d", 0, "b").unwrap();
        q.shuffle(false, "b");
        assert_eq!(q.step("b", false, |id| id == "a").unwrap().0, "a");
        q.edit("clear", "", 0, "b").unwrap();
        assert!(!q.automatic && q.ids.is_empty());
    }
}
