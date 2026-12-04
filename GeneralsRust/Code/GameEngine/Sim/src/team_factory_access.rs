//! Per-world factory access and the boundary for deferred Team callbacks.

use std::fmt::Debug;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::sync::{Arc, LockResult, Mutex, MutexGuard, PoisonError, TryLockError, TryLockResult};

/// The host supplies concrete effects. The simulation access layer owns when
/// a batch can leave the factory or must be retained by detached admission.
pub trait TeamFactoryCallbacks {
    type Batch: Debug;

    fn take_callbacks(&mut self) -> Option<Self::Batch>;
    fn dispatch_callbacks(batch: Self::Batch);
}

#[derive(Debug)]
struct TeamFactoryState<F: TeamFactoryCallbacks> {
    factory: F,
    staged: Option<Vec<F::Batch>>,
}

/// Factory lock whose mutation guard dispatches callbacks only after unlock.
#[derive(Debug)]
pub struct TeamFactoryMutex<F: TeamFactoryCallbacks> {
    state: Mutex<TeamFactoryState<F>>,
}

impl<F: TeamFactoryCallbacks> TeamFactoryMutex<F> {
    pub fn new(factory: F) -> Self {
        Self {
            state: Mutex::new(TeamFactoryState {
                factory,
                staged: None,
            }),
        }
    }

    pub fn lock(&self) -> LockResult<TeamFactoryGuard<'_, F>> {
        match self.state.lock() {
            Ok(inner) => Ok(TeamFactoryGuard { inner: Some(inner) }),
            Err(error) => Err(PoisonError::new(TeamFactoryGuard {
                inner: Some(error.into_inner()),
            })),
        }
    }

    pub fn try_lock(&self) -> TryLockResult<TeamFactoryGuard<'_, F>> {
        match self.state.try_lock() {
            Ok(inner) => Ok(TeamFactoryGuard { inner: Some(inner) }),
            Err(TryLockError::Poisoned(error)) => {
                Err(TryLockError::Poisoned(PoisonError::new(TeamFactoryGuard {
                    inner: Some(error.into_inner()),
                })))
            }
            Err(TryLockError::WouldBlock) => Err(TryLockError::WouldBlock),
        }
    }

    /// Access a factory without creating a callback boundary. The caller
    /// selects whether a poisoned access should be recovered or rejected.
    pub fn with_unflushed<R>(&self, access: impl FnOnce(LockResult<&mut F>) -> R) -> R {
        match self.state.lock() {
            Ok(mut state) => access(Ok(&mut state.factory)),
            Err(mut error) => access(Err(PoisonError::new(&mut error.get_mut().factory))),
        }
    }

    /// Exchange factories during whole-world replacement without delivery.
    pub fn replace_for_world_boundary(&self, next: F) -> F {
        self.with_unflushed(|factory| {
            std::mem::replace(factory.unwrap_or_else(PoisonError::into_inner), next)
        })
    }

    pub fn begin_stage(self: &Arc<Self>) -> Option<TeamCallbackStage<F>> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.staged.is_some() {
            return None;
        }
        state.staged = Some(Vec::new());
        Some(TeamCallbackStage {
            factory: Some(Arc::clone(self)),
            _thread_affinity: PhantomData,
        })
    }

    pub fn stage_active(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .staged
            .is_some()
    }

    fn finish_stage(&self) -> Vec<F::Batch> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .staged
            .take()
            .expect("team callback stage is active while its token exists")
    }
}

pub struct TeamFactoryGuard<'a, F: TeamFactoryCallbacks> {
    inner: Option<MutexGuard<'a, TeamFactoryState<F>>>,
}

impl<F: TeamFactoryCallbacks> Deref for TeamFactoryGuard<'_, F> {
    type Target = F;

    fn deref(&self) -> &F {
        &self
            .inner
            .as_ref()
            .expect("live team factory guard")
            .factory
    }
}

impl<F: TeamFactoryCallbacks> DerefMut for TeamFactoryGuard<'_, F> {
    fn deref_mut(&mut self) -> &mut F {
        &mut self
            .inner
            .as_mut()
            .expect("live team factory guard")
            .factory
    }
}

impl<F: TeamFactoryCallbacks> Drop for TeamFactoryGuard<'_, F> {
    fn drop(&mut self) {
        let Some(mut state) = self.inner.take() else {
            return;
        };
        let Some(batch) = state.factory.take_callbacks() else {
            return;
        };
        if let Some(staged) = &mut state.staged {
            staged.push(batch);
            return;
        }
        drop(state);
        F::dispatch_callbacks(batch);
    }
}

/// A detached admission holds callbacks until its receiving host preflights
/// the batches. Dropping the token rolls back only this world's stage.
#[must_use = "keep the team callback stage alive during detached admission"]
pub struct TeamCallbackStage<F: TeamFactoryCallbacks> {
    factory: Option<Arc<TeamFactoryMutex<F>>>,
    _thread_affinity: PhantomData<Rc<()>>,
}

impl<F: TeamFactoryCallbacks> TeamCallbackStage<F> {
    pub fn finish(mut self) -> Vec<F::Batch> {
        self.factory
            .take()
            .expect("live team callback stage")
            .finish_stage()
    }
}

impl<F: TeamFactoryCallbacks> Drop for TeamCallbackStage<F> {
    fn drop(&mut self) {
        if let Some(factory) = self.factory.take() {
            drop(factory.finish_stage());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Weak;

    #[derive(Debug)]
    struct Delivery {
        owner: Weak<TeamFactoryMutex<Fixture>>,
        delivered: Arc<Mutex<Vec<u32>>>,
        value: u32,
    }

    #[derive(Default)]
    struct Fixture {
        next: Option<Delivery>,
    }

    impl TeamFactoryCallbacks for Fixture {
        type Batch = Delivery;

        fn take_callbacks(&mut self) -> Option<Delivery> {
            self.next.take()
        }

        fn dispatch_callbacks(batch: Delivery) {
            let owner = batch.owner.upgrade().expect("callback owner");
            assert!(
                owner.try_lock().is_ok(),
                "delivery requires an unlocked factory"
            );
            batch.delivered.lock().unwrap().push(batch.value);
        }
    }

    fn queue(
        owner: &Arc<TeamFactoryMutex<Fixture>>,
        delivered: &Arc<Mutex<Vec<u32>>>,
        value: u32,
    ) -> Delivery {
        Delivery {
            owner: Arc::downgrade(owner),
            delivered: Arc::clone(delivered),
            value,
        }
    }

    #[test]
    fn observation_preserves_pending_callbacks_and_delivery_unlocks_first() {
        let world = Arc::new(TeamFactoryMutex::new(Fixture::default()));
        let delivered = Arc::new(Mutex::new(Vec::new()));
        world.with_unflushed(|owner| owner.unwrap().next = Some(queue(&world, &delivered, 1)));
        assert!(world.with_unflushed(|owner| owner.unwrap().next.is_some()));
        assert!(delivered.lock().unwrap().is_empty());
        drop(world.lock().unwrap());
        assert_eq!(*delivered.lock().unwrap(), [1]);
    }

    #[test]
    fn finishing_or_dropping_a_stage_cannot_deliver_its_batches_to_a_peer() {
        let world = Arc::new(TeamFactoryMutex::new(Fixture::default()));
        let peer = Arc::new(TeamFactoryMutex::new(Fixture::default()));
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let world_stage = world.begin_stage().unwrap();
        let peer_stage = peer.begin_stage().unwrap();
        assert!(world.begin_stage().is_none());

        world.lock().unwrap().next = Some(queue(&world, &delivered, 1));
        world.lock().unwrap().next = Some(queue(&world, &delivered, 2));
        peer.lock().unwrap().next = Some(queue(&peer, &delivered, 3));
        let batches = world_stage.finish();
        assert_eq!(
            batches.iter().map(|batch| batch.value).collect::<Vec<_>>(),
            [1, 2]
        );
        assert!(!world.stage_active() && peer.stage_active());
        drop(peer_stage);
        assert!(!peer.stage_active());
        assert!(delivered.lock().unwrap().is_empty());

        peer.lock().unwrap().next = Some(queue(&peer, &delivered, 4));
        assert_eq!(*delivered.lock().unwrap(), [4]);
    }
}
