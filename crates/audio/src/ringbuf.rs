//! Lock-free bounded single-producer, single-consumer (SPSC) ring buffer for
//! real-time `f32` PCM audio samples.
//!
//! Design guarantees:
//! - Fixed pre-allocated backing storage (`Box<[UnsafeCell<f32>]>`) allocated once
//!   at construction time.
//! - Synchronization uses only `AtomicUsize` with `Acquire`/`Release` ordering.
//! - Zero mutexes, zero allocations, and zero I/O on the consumer (audio callback)
//!   and producer hot paths.

use std::cell::UnsafeCell;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Cache-line padded wrapper to prevent false sharing between the producer's
/// `write_idx` and the consumer's `read_idx`.
#[repr(align(64))]
struct CachePadded<T>(T);

struct RingInner {
    buffer: Box<[UnsafeCell<f32>]>,
    /// Total allocated slots (`usable_capacity + 1`). One sentinel slot
    /// unambiguously distinguishes the full state from the empty state without
    /// relying on wrapping arithmetic or extra atomics.
    slots: usize,
    /// Next slot index to be read by the consumer. Only mutated by the consumer.
    read_idx: CachePadded<AtomicUsize>,
    /// Next slot index to be written by the producer. Only mutated by the producer.
    write_idx: CachePadded<AtomicUsize>,
}

// SAFETY: `RingInner` is only accessed concurrently through a single `AudioProducer`
// and a single `AudioConsumer` (neither implements `Clone`).
// - `write_idx` is exclusively written by the producer; `read_idx` is exclusively
//   written by the consumer.
// - Producer only writes slots strictly outside the consumer's readable range
//   `[read_idx, write_idx)` (modulo `slots`), after an `Acquire` load of `read_idx`,
//   and publishes writes via a `Release` store to `write_idx`.
// - Consumer only reads slots strictly inside `[read_idx, write_idx)` (modulo `slots`),
//   after an `Acquire` load of `write_idx`, and releases consumed slots via a `Release`
//   store to `read_idx`.
// Therefore, no slot in `buffer` is ever concurrently read and written or written by
// two threads.
unsafe impl Send for RingInner {}
// SAFETY: See `Send` invariants above. Shared references (`&RingInner`) only expose
// atomic loads of `read_idx`/`write_idx` unless guarded by exclusive `&mut` access on
// the sole producer or sole consumer handle.
unsafe impl Sync for RingInner {}

impl RingInner {
    fn new(capacity: usize) -> Self {
        assert!(
            capacity > 0,
            "SpscRingBuffer capacity must be greater than 0"
        );
        let slots = capacity
            .checked_add(1)
            .expect("SpscRingBuffer capacity overflow");

        let mut vec = Vec::with_capacity(slots);
        for _ in 0..slots {
            vec.push(UnsafeCell::new(0.0));
        }

        Self {
            buffer: vec.into_boxed_slice(),
            slots,
            read_idx: CachePadded(AtomicUsize::new(0)),
            write_idx: CachePadded(AtomicUsize::new(0)),
        }
    }

    #[inline]
    fn capacity(&self) -> usize {
        self.slots - 1
    }

    #[inline]
    fn available_read_from(read: usize, write: usize, slots: usize) -> usize {
        if write >= read {
            write - read
        } else {
            slots - (read - write)
        }
    }

    #[inline]
    fn available_write_from(read: usize, write: usize, slots: usize) -> usize {
        if read > write {
            read - write - 1
        } else {
            slots - (write - read) - 1
        }
    }

    #[inline]
    fn advance(idx: usize, count: usize, slots: usize) -> usize {
        let next = idx + count;
        if next >= slots {
            next - slots
        } else {
            next
        }
    }

    #[inline]
    fn len_relaxed(&self) -> usize {
        let read = self.read_idx.0.load(Ordering::Acquire);
        let write = self.write_idx.0.load(Ordering::Acquire);
        Self::available_read_from(read, write, self.slots)
    }

    /// Producer-side slice push.
    ///
    /// # Safety
    /// Caller must hold exclusive producer ownership (no concurrent call to `push_slice`).
    unsafe fn push_slice_unchecked(&self, samples: &[f32]) -> usize {
        if samples.is_empty() {
            return 0;
        }

        let write = self.write_idx.0.load(Ordering::Relaxed);
        let read = self.read_idx.0.load(Ordering::Acquire);
        let free = Self::available_write_from(read, write, self.slots);
        let to_write = samples.len().min(free);
        if to_write == 0 {
            return 0;
        }

        let first = to_write.min(self.slots - write);
        for (offset, &sample) in samples[..first].iter().enumerate() {
            // SAFETY: `write + offset < self.slots`, and all indices in the free
            // region are exclusively owned by the producer until `write_idx` is
            // updated with `Release` ordering.
            unsafe {
                *self.buffer[write + offset].get() = sample;
            }
        }

        let second = to_write - first;
        if second > 0 {
            for (offset, &sample) in samples[first..to_write].iter().enumerate() {
                // SAFETY: Wrap-around region `0..second` is strictly before `read`
                // (leaving at least one sentinel slot) and exclusively owned by the
                // producer until `write_idx` is published.
                unsafe {
                    *self.buffer[offset].get() = sample;
                }
            }
        }

        let new_write = Self::advance(write, to_write, self.slots);
        self.write_idx.0.store(new_write, Ordering::Release);
        to_write
    }

    /// Consumer-side slice pop.
    ///
    /// # Safety
    /// Caller must hold exclusive consumer ownership (no concurrent call to `pop_slice`
    /// or `clear_consumer_unchecked`).
    unsafe fn pop_slice_unchecked(&self, out: &mut [f32]) -> usize {
        if out.is_empty() {
            return 0;
        }

        let read = self.read_idx.0.load(Ordering::Relaxed);
        let write = self.write_idx.0.load(Ordering::Acquire);
        let avail = Self::available_read_from(read, write, self.slots);
        let to_read = out.len().min(avail);
        if to_read == 0 {
            return 0;
        }

        let first = to_read.min(self.slots - read);
        for (offset, dst) in out[..first].iter_mut().enumerate() {
            // SAFETY: `read + offset < self.slots`, and the `Acquire` load of
            // `write_idx` synchronizes with the producer's `Release` store, ensuring
            // these slots are initialized and immutable until `read_idx` advances.
            *dst = unsafe { *self.buffer[read + offset].get() };
        }

        let second = to_read - first;
        if second > 0 {
            for (offset, dst) in out[first..to_read].iter_mut().enumerate() {
                // SAFETY: Wrap-around region `0..second` is strictly within the
                // published readable range `[read, write)` (mod `slots`).
                *dst = unsafe { *self.buffer[offset].get() };
            }
        }

        let new_read = Self::advance(read, to_read, self.slots);
        self.read_idx.0.store(new_read, Ordering::Release);
        to_read
    }

    /// Consumer-side lock-free drain.
    ///
    /// # Safety
    /// Caller must hold exclusive consumer ownership.
    unsafe fn clear_consumer_unchecked(&self) {
        let write = self.write_idx.0.load(Ordering::Acquire);
        self.read_idx.0.store(write, Ordering::Release);
    }
}

/// Lock-free bounded SPSC ring buffer for `f32` PCM samples.
///
/// Can be used directly on a single thread or split via [`SpscRingBuffer::split`] into
/// independent [`AudioProducer`] and [`AudioConsumer`] halves for cross-thread
/// real-time audio streaming.
pub struct SpscRingBuffer {
    inner: Arc<RingInner>,
}

impl SpscRingBuffer {
    /// Creates a new ring buffer capable of holding up to `capacity` `f32` samples.
    ///
    /// # Panics
    /// Panics if `capacity == 0` or `capacity == usize::MAX`.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Arc::new(RingInner::new(capacity)),
        }
    }

    /// Splits this ring buffer into a single producer and a single consumer handle.
    #[must_use]
    pub fn split(self) -> (AudioProducer, AudioConsumer) {
        let producer = AudioProducer {
            inner: Arc::clone(&self.inner),
        };
        let consumer = AudioConsumer { inner: self.inner };
        (producer, consumer)
    }

    /// Maximum number of `f32` samples this ring buffer can hold simultaneously.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.inner.capacity()
    }

    /// Current number of readable samples buffered.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.len_relaxed()
    }

    /// Returns `true` if no samples are currently buffered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns `true` if the ring buffer is completely full.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.len() == self.capacity()
    }

    /// Number of samples currently available to read.
    #[must_use]
    pub fn available_read(&self) -> usize {
        self.len()
    }

    /// Number of free sample slots currently available to write.
    #[must_use]
    pub fn available_write(&self) -> usize {
        self.capacity() - self.len()
    }

    /// Pushes a single sample. Returns `false` if the buffer is full.
    pub fn push(&mut self, sample: f32) -> bool {
        self.push_slice(&[sample]) == 1
    }

    /// Pushes as many samples as fit without blocking. Returns the count written.
    pub fn push_slice(&mut self, samples: &[f32]) -> usize {
        // SAFETY: `&mut self` guarantees exclusive access to both producer and consumer.
        unsafe { self.inner.push_slice_unchecked(samples) }
    }

    /// Pops a single sample, or `None` if empty.
    pub fn pop(&mut self) -> Option<f32> {
        let mut sample = [0.0_f32; 1];
        if self.pop_slice(&mut sample) == 1 {
            Some(sample[0])
        } else {
            None
        }
    }

    /// Pops up to `out.len()` samples without blocking. Returns the count read.
    pub fn pop_slice(&mut self, out: &mut [f32]) -> usize {
        // SAFETY: `&mut self` guarantees exclusive access to both producer and consumer.
        unsafe { self.inner.pop_slice_unchecked(out) }
    }

    /// Discards all buffered samples.
    pub fn clear(&mut self) {
        // SAFETY: `&mut self` guarantees exclusive access.
        unsafe { self.inner.clear_consumer_unchecked() };
    }
}

impl fmt::Debug for SpscRingBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpscRingBuffer")
            .field("capacity", &self.capacity())
            .field("len", &self.len())
            .finish()
    }
}

/// Producer half of a split [`SpscRingBuffer`].
///
/// Lock-free, wait-free, and allocation-free on all push operations.
pub struct AudioProducer {
    inner: Arc<RingInner>,
}

impl AudioProducer {
    /// Maximum number of `f32` samples the backing buffer can hold.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.inner.capacity()
    }

    /// Approximate number of samples currently queued in the buffer.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.len_relaxed()
    }

    /// Returns `true` if no samples are currently buffered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns `true` if no free slots are currently available for writing.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.available_write() == 0
    }

    /// Number of free sample slots available for writing.
    #[must_use]
    pub fn available_write(&self) -> usize {
        let write = self.inner.write_idx.0.load(Ordering::Relaxed);
        let read = self.inner.read_idx.0.load(Ordering::Acquire);
        RingInner::available_write_from(read, write, self.inner.slots)
    }

    /// Pushes a single `f32` sample. Returns `false` if the buffer is full.
    pub fn push(&mut self, sample: f32) -> bool {
        self.push_slice(&[sample]) == 1
    }

    /// Pushes as many samples from `samples` as fit without blocking.
    /// Returns the number of samples written.
    pub fn push_slice(&mut self, samples: &[f32]) -> usize {
        // SAFETY: `AudioProducer` is not `Clone` and `&mut self` guarantees
        // exclusive producer access.
        unsafe { self.inner.push_slice_unchecked(samples) }
    }
}

impl fmt::Debug for AudioProducer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioProducer")
            .field("capacity", &self.capacity())
            .field("available_write", &self.available_write())
            .finish()
    }
}

/// Consumer half of a split [`SpscRingBuffer`].
///
/// Designed for real-time audio output callbacks: zero mutexes, zero heap
/// allocations, and zero I/O on every operation.
pub struct AudioConsumer {
    inner: Arc<RingInner>,
}

impl AudioConsumer {
    /// Maximum number of `f32` samples the backing buffer can hold.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.inner.capacity()
    }

    /// Number of samples currently available to read.
    #[must_use]
    pub fn len(&self) -> usize {
        self.available_read()
    }

    /// Returns `true` if no samples are currently available to read.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.available_read() == 0
    }

    /// Number of samples currently available to read.
    #[must_use]
    pub fn available_read(&self) -> usize {
        let read = self.inner.read_idx.0.load(Ordering::Relaxed);
        let write = self.inner.write_idx.0.load(Ordering::Acquire);
        RingInner::available_read_from(read, write, self.inner.slots)
    }

    /// Pops a single `f32` sample, or `None` if empty.
    pub fn pop(&mut self) -> Option<f32> {
        let mut sample = [0.0_f32; 1];
        if self.pop_slice(&mut sample) == 1 {
            Some(sample[0])
        } else {
            None
        }
    }

    /// Pops up to `out.len()` samples without blocking. Returns the count read.
    pub fn pop_slice(&mut self, out: &mut [f32]) -> usize {
        // SAFETY: `AudioConsumer` is not `Clone` and `&mut self` guarantees
        // exclusive consumer access.
        unsafe { self.inner.pop_slice_unchecked(out) }
    }

    /// Pops samples into `out` and zero-fills any remaining tail on underrun.
    /// Returns the number of actual audio samples read before silence padding.
    pub fn pop_into_or_silence(&mut self, out: &mut [f32]) -> usize {
        let read = self.pop_slice(out);
        if read < out.len() {
            out[read..].fill(0.0);
        }
        read
    }

    /// Lock-free drain of all currently buffered samples from the consumer side.
    pub fn clear(&mut self) {
        // SAFETY: `AudioConsumer` is not `Clone` and `&mut self` guarantees
        // exclusive consumer access.
        unsafe { self.inner.clear_consumer_unchecked() };
    }
}

impl fmt::Debug for AudioConsumer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioConsumer")
            .field("capacity", &self.capacity())
            .field("available_read", &self.available_read())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn wrap_around_preserves_exact_order() {
        let mut rb = SpscRingBuffer::new(8);
        assert_eq!(rb.capacity(), 8);
        assert!(rb.is_empty());

        // Fill 6 samples and drain 4 to advance head/tail into the middle.
        let written = rb.push_slice(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(written, 6);
        assert_eq!(rb.len(), 6);

        let mut out = [0.0_f32; 4];
        assert_eq!(rb.pop_slice(&mut out), 4);
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(rb.len(), 2);

        // Push 6 more samples — this forces wrap-around across the end of the backing array.
        let written2 = rb.push_slice(&[7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0]);
        assert_eq!(written2, 6); // Only 6 free slots (2 already occupied, cap = 8).
        assert!(rb.is_full());
        assert!(!rb.push(99.0));

        let mut drained = [0.0_f32; 8];
        assert_eq!(rb.pop_slice(&mut drained), 8);
        assert_eq!(drained, [5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]);
        assert!(rb.is_empty());
        assert_eq!(rb.pop(), None);
    }

    #[test]
    fn consumer_pop_into_or_silence_pads_underrun() {
        let (mut prod, mut cons) = SpscRingBuffer::new(8).split();
        assert_eq!(prod.push_slice(&[0.25, -0.5, 0.75]), 3);

        let mut out = [1.0_f32; 6];
        let read = cons.pop_into_or_silence(&mut out);
        assert_eq!(read, 3);
        assert_eq!(out, [0.25, -0.5, 0.75, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn consumer_clear_drains_buffered_samples() {
        let (mut prod, mut cons) = SpscRingBuffer::new(16).split();
        assert_eq!(prod.push_slice(&[1.0, 2.0, 3.0, 4.0]), 4);
        assert_eq!(cons.available_read(), 4);
        cons.clear();
        assert!(cons.is_empty());
        assert_eq!(prod.available_write(), 16);
    }

    #[test]
    fn spsc_concurrent_transfer_is_lossless_and_ordered() {
        const TOTAL_SAMPLES: usize = 200_000;
        let (mut producer, mut consumer) = SpscRingBuffer::new(257).split();

        let producer_handle = thread::spawn(move || {
            let mut sent = 0usize;
            let mut batch = [0.0_f32; 64];
            while sent < TOTAL_SAMPLES {
                let count = (TOTAL_SAMPLES - sent).min(batch.len());
                for (i, slot) in batch[..count].iter_mut().enumerate() {
                    *slot = (sent + i) as f32;
                }
                let mut offset = 0;
                while offset < count {
                    let pushed = producer.push_slice(&batch[offset..count]);
                    if pushed == 0 {
                        thread::yield_now();
                    } else {
                        offset += pushed;
                    }
                }
                sent += count;
            }
        });

        let mut received = 0usize;
        let mut buf = [0.0_f32; 53];
        while received < TOTAL_SAMPLES {
            let popped = consumer.pop_slice(&mut buf);
            if popped == 0 {
                thread::yield_now();
                continue;
            }
            for &sample in &buf[..popped] {
                assert_eq!(
                    sample, received as f32,
                    "sample mismatch at index {received}"
                );
                received += 1;
            }
        }

        producer_handle
            .join()
            .expect("producer thread should finish cleanly");
        assert!(consumer.is_empty());
    }
}
