//! What a thread of the system fills and the application empties, with the waker that tells the
//! application to look.

use std::sync::Mutex;

use cpui::Waker;

pub(crate) struct Mailbox<T> {
    queue: Mutex<Vec<T>>,
    waker: Mutex<Option<Waker>>,
}

impl<T> Default for Mailbox<T> {
    fn default() -> Self {
        Mailbox {
            queue: Mutex::default(),
            waker: Mutex::default(),
        }
    }
}

impl<T> std::fmt::Debug for Mailbox<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mailbox").finish_non_exhaustive()
    }
}

impl<T> Mailbox<T> {
    /// Queues `item` and requests a frame.
    pub(crate) fn push(&self, item: T) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.push(item);
        }
        let waker = self.waker.lock().ok().and_then(|slot| slot.clone());
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Keeps `waker`, unless one is kept already.
    pub(crate) fn wake_with(&self, waker: Waker) {
        if let Ok(mut slot) = self.waker.lock() {
            slot.get_or_insert(waker);
        }
    }

    /// Everything queued since the last call, oldest first.
    pub(crate) fn take(&self) -> impl Iterator<Item = T> + use<T> {
        let taken = self
            .queue
            .lock()
            .map(|mut queue| std::mem::take(&mut *queue))
            .unwrap_or_default();
        taken.into_iter()
    }
}
