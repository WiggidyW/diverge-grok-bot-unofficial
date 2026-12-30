//! A value the whole program shares, read and changed at once by code
//! that never waits: what the desktop is doing, what is watched.
//!
//! It is Tokio's watch channel, whose sender holds the value. A read or
//! a change is over before it returns, and a change is told to whoever
//! [subscribed](Shared::subscribe).

use tokio::sync::{OnceCell, watch};

/// One shared value, its type's default until it is changed.
pub struct Shared<T>(OnceCell<watch::Sender<T>>);

impl<T: Default> Shared<T> {
    /// The value, not made until it is first used.
    pub const fn new() -> Shared<T> {
        Shared(OnceCell::const_new())
    }

    /// The sender that holds the value.
    fn held(&self) -> &watch::Sender<T> {
        loop {
            if let Some(held) = self.0.get() {
                return held;
            }
            // Another may have made it first, or be making it: then
            // theirs is the one.
            let _ = self.0.set(watch::Sender::new(T::default()));
        }
    }

    /// Read it.
    pub fn read<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        read(&self.held().borrow())
    }

    /// Change it, one change at a time. Neither this nor [`read`](Self::read)
    /// may be called on the same value from within.
    pub fn change<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
        let mut answer = None;
        self.held().send_modify(|held| answer = Some(change(held)));
        answer.expect("the change was made")
    }

    /// Whoever holds what this answers is told of every change from now
    /// on.
    pub fn subscribe(&self) -> watch::Receiver<T> {
        self.held().subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_change_is_read_and_told_of() {
        static COUNT: Shared<u64> = Shared::new();
        let mut told = COUNT.subscribe();
        assert_eq!(COUNT.change(|count| std::mem::replace(count, 7)), 0);
        assert_eq!(COUNT.read(|count| *count), 7);
        told.changed().await.expect("told");
        assert_eq!(*told.borrow(), 7);
    }
}
