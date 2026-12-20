use super::resident_or_create;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use windows::Win32::Graphics::Direct3D12::ID3D12PipelineState;

pub(super) fn for_demand<'a>(name: &'a str, kind: &str, offline: bool) -> Option<Flight<'a, ID3D12PipelineState>> {
    static ACTIVE: LazyLock<Flights<ID3D12PipelineState>> = LazyLock::new(Default::default);
    (kind == "mesh" && !offline && super::super::make::DEMAND_WORKER.get()).then(|| Flight::join(&ACTIVE, name))
}

type Slot<T> = Arc<Mutex<Option<T>>>;
type Flights<T> = Mutex<HashMap<String, (usize, Slot<T>)>>;

pub(super) struct Flight<'a, T> {
    flights: &'a Flights<T>,
    name: &'a str,
    slot: Slot<T>,
}

impl<'a, T: Clone> Flight<'a, T> {
    fn join(flights: &'a Flights<T>, name: &'a str) -> Self {
        let mut active = flights.lock().unwrap_or_else(|e| e.into_inner());
        let (users, slot) = active.entry(name.to_owned()).or_default();
        *users += 1;
        Self { flights, name, slot: slot.clone() }
    }

    pub(super) fn load<E>(self, create: impl FnOnce() -> Result<T, E>) -> Result<(T, bool), E> {
        resident_or_create(&self.slot, true, create)
    }
}

impl<T> Drop for Flight<'_, T> {
    fn drop(&mut self) {
        let mut active = self.flights.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((users, _)) = active.get_mut(self.name) {
            *users -= 1;
            if *users == 0 {
                active.remove(self.name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_mesh_aliases_share_only_the_live_object() {
        let flights = Flights::default();
        let start = std::sync::Barrier::new(2);
        let run = || {
            let flight = Flight::join(&flights, "mesh");
            start.wait();
            flight.load(|| Ok::<_, ()>(Arc::new(1))).unwrap()
        };
        let ((a, reused_a), (b, reused_b)) = std::thread::scope(|scope| {
            let first = scope.spawn(run);
            let second = run();
            (first.join().unwrap(), second)
        });
        assert_ne!(reused_a, reused_b);
        assert!(Arc::ptr_eq(&a, &b));
        assert!(flights.lock().unwrap().is_empty());
        let weak = Arc::downgrade(&a);
        drop((a, b));
        assert!(weak.upgrade().is_none());
        assert_eq!(Flight::join(&flights, "mesh").load(|| Ok::<_, ()>(Arc::new(2))), Ok((Arc::new(2), false)));
    }

    #[test]
    fn independent_mesh_calls_progress_and_failure_does_not_poison_an_alias() {
        let flights = Flights::default();
        let alias = Flight::join(&flights, "a");
        let failed = Flight::join(&flights, "a").load(|| {
            assert_eq!(Flight::join(&flights, "b").load(|| Ok::<_, ()>(2)), Ok((2, false)));
            Err("refused")
        });
        assert_eq!(failed, Err("refused"));
        assert_eq!(alias.load(|| Ok::<_, ()>(1)), Ok((1, false)));
        assert!(flights.lock().unwrap().is_empty());
    }

    #[test]
    fn cold_compute_alias_can_finish_before_first_compiler_returns() {
        let entry = Mutex::new(None);
        let outer = resident_or_create(&entry, false, || {
            assert!(entry.try_lock().is_ok());
            assert_eq!(resident_or_create(&entry, false, || Ok::<_, ()>(2)), Ok((2, false)));
            Ok::<_, ()>(1)
        });
        assert_eq!(outer, Ok((2, false)));
        assert_eq!(resident_or_create(&entry, false, || unreachable!()), Ok::<_, ()>((2, true)));
    }
}
