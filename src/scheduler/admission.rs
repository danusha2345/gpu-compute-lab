//! Optional submission order for cooperative clients of ONE chosen device.
//! The owning application dequeues only when it can issue a unit of work.
//! No thread scheduling, device selection, preemption or migration.
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Normal,
    Interactive,
}

/// FIFO within each class. If normal work is waiting, serve it after at
/// most `burst` interactive selections. This is a count, not a time budget.
/// A single caller owns the queue and synchronizes its own producers.
pub struct ReadyQueue<T> {
    normal: VecDeque<T>,
    interactive: VecDeque<T>,
    capacity: usize,
    burst: usize,
    consecutive: usize,
}

impl<T> ReadyQueue<T> {
    pub fn new(capacity: usize, burst: usize) -> Result<Self, &'static str> {
        if capacity == 0 || burst == 0 {
            return Err("capacity and interactive burst must be positive");
        }
        Ok(Self {
            normal: VecDeque::new(),
            interactive: VecDeque::new(),
            capacity,
            burst,
            consecutive: 0,
        })
    }

    /// Backpressure returns ownership to the submitting client.
    pub fn push(&mut self, priority: Priority, item: T) -> Result<(), T> {
        if self.normal.len() + self.interactive.len() >= self.capacity {
            return Err(item);
        }
        let queue = match priority {
            Priority::Normal => &mut self.normal,
            Priority::Interactive => &mut self.interactive,
        };
        if queue.try_reserve(1).is_err() {
            return Err(item);
        }
        queue.push_back(item);
        Ok(())
    }

    pub fn pop(&mut self) -> Option<T> {
        if self.normal.is_empty() {
            self.consecutive = 0;
            return self.interactive.pop_front();
        }
        if self.consecutive < self.burst
            && let Some(item) = self.interactive.pop_front()
        {
            self.consecutive += 1;
            return Some(item);
        }
        self.consecutive = 0;
        self.normal.pop_front()
    }

    /// Drop only unsubmitted work. Callers still own in-flight completions.
    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        self.interactive.retain(&mut keep);
        self.normal.retain(keep);
        if self.normal.is_empty() {
            self.consecutive = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Priority::*, ReadyQueue};

    #[test]
    fn priority_is_explicit_and_limited() {
        let mut q = ReadyQueue::new(7, 2).unwrap();
        for job in [10, 11] {
            q.push(Normal, job).unwrap();
        }
        for job in 1..=5 {
            q.push(Interactive, job).unwrap();
        }
        assert_eq!(q.push(Interactive, 6), Err(6));
        assert_eq!(
            std::iter::from_fn(|| q.pop()).collect::<Vec<_>>(),
            [1, 2, 10, 3, 4, 11, 5]
        );
        assert!(ReadyQueue::<u8>::new(0, 1).is_err());
        assert!(ReadyQueue::<u8>::new(1, 0).is_err());
    }

    #[test]
    fn busy_producers_do_not_starve_normal_and_devices_do_not_share_state() {
        let mut a = ReadyQueue::new(3, 1).unwrap();
        let mut b = ReadyQueue::new(3, 1).unwrap();
        for queue in [&mut a, &mut b] {
            queue.push(Normal, 0).unwrap();
            queue.push(Interactive, 1).unwrap();
        }
        assert_eq!(a.pop(), Some(1));
        a.push(Interactive, 2).unwrap();
        assert_eq!(b.pop(), Some(1));
        assert_eq!(a.pop(), Some(0));
        a.retain(|&v| v != 2);
        assert_eq!(a.pop(), None);
        assert_eq!(b.pop(), Some(0));
    }

    #[test]
    fn cancellation_preserves_other_clients_and_fifo() {
        let mut q = ReadyQueue::new(5, 1).unwrap();
        for job in [1, 2, 3] {
            q.push(Normal, job).unwrap();
        }
        q.push(Interactive, 4).unwrap();
        q.push(Interactive, 5).unwrap();
        q.retain(|&v| v != 2 && v != 4);
        assert_eq!(
            [q.pop(), q.pop(), q.pop(), q.pop()],
            [Some(5), Some(1), Some(3), None]
        );
    }
}
