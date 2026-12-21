use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use super::{Shape, make_shape};

type Key = ([u32; 14], u32, bool);
const LIMIT: usize = 4096;

struct Layouts {
    entries: BTreeMap<Key, Option<Arc<Shape>>>,
    order: VecDeque<Key>,
    evicted: u64,
}

impl Layouts {
    const fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            order: VecDeque::new(),
            evicted: 0,
        }
    }

    fn insert(&mut self, key: Key, value: Option<Arc<Shape>>, limit: Option<usize>) -> Option<Arc<Shape>> {
        let mut retired = None;
        if let Some(limit) = limit {
            if self.order.len() >= limit
                && let Some(old) = self.order.pop_front()
            {
                retired = self.entries.remove(&old).flatten();
                self.evicted += 1;
            }
            self.order.push_back(key);
        }
        self.entries.insert(key, value);
        retired
    }
}

static CACHE: Mutex<Layouts> = Mutex::new(Layouts::new());

fn cache(layouts: &Mutex<Layouts>, key: Key, made: Option<Arc<Shape>>, limit: Option<usize>) -> Option<Arc<Shape>> {
    let mut layouts = layouts.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(hit) = layouts.entries.get(&key) {
        return hit.clone();
    }
    let retired = layouts.insert(key, made.clone(), limit);
    drop(layouts);
    drop(retired);
    made
}

pub(super) fn cached_shape(desc: &[u32; 14], first: u32, handle: bool) -> Option<Arc<Shape>> {
    let key = (*desc, first, handle);
    if let Some(s) = CACHE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entries
        .get(&key)
    {
        return s.clone();
    }
    let made = make_shape(desc, first, handle).map(Arc::new);
    let limit = crate::diag::long_session::enabled().then_some(LIMIT);
    cache(&CACHE, key, made, limit)
}

pub(crate) fn layout_counts() -> Option<(usize, u64)> {
    let cache = CACHE.try_lock().ok()?;
    Some((cache.entries.len(), cache.evicted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_churn_bounds_negative_entries_and_releases_only_cache_ownership() {
        let layouts = Mutex::new(Layouts::new());
        let key = [3, 0, 0, 0, 48, 0, 48, 0x10001, 28, 1, 0, 1, 0, 0];
        let id = (key, 0, true);
        let live = cache(&layouts, id, make_shape(&key, 0, true).map(Arc::new), Some(LIMIT)).unwrap();
        assert!(Arc::ptr_eq(&live, &cache(&layouts, id, None, Some(LIMIT)).unwrap()));
        for first in 1..=LIMIT as u32 {
            assert!(cache(&layouts, (key, first, true), None, Some(LIMIT)).is_none());
        }
        let layouts = layouts.lock().unwrap();
        assert_eq!(layouts.entries.len(), LIMIT);
        assert_eq!(layouts.order.len(), LIMIT);
        assert_eq!(layouts.evicted, 1);
        assert!(!layouts.entries.contains_key(&id));
        assert_eq!(Arc::strong_count(&live), 1);
        assert_eq!(live.base, 0);
    }

    #[test]
    fn concurrent_shape_misses_share_one_cached_arc() {
        let key = [3, 0, 0, 0, 48, 0, 48, 0x10001, 28, 1, 0, 1, 0, 0];
        let start = Arc::new(std::sync::Barrier::new(8));
        let made: Vec<Arc<Shape>> = (0..8)
            .map(|_| {
                let start = start.clone();
                std::thread::spawn(move || {
                    start.wait();
                    cached_shape(&key, 0, true).unwrap()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        let cached = cached_shape(&key, 0, true).unwrap();
        assert!(made.iter().all(|s| Arc::ptr_eq(s, &cached)));
    }
}
