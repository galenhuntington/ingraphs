//! Bounded, ordered input batches for parallel work with serial I/O.

pub fn batches<T>(mut input: impl Iterator<Item = T>, size: usize) -> impl Iterator<Item = Vec<T>> {
    assert!(size > 0, "batch size must be positive");
    std::iter::from_fn(move || {
        let batch: Vec<_> = input.by_ref().take(size).collect();
        (!batch.is_empty()).then_some(batch)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn bounded_read_ahead_and_short_last_batch() {
        let read = Cell::new(0);
        let input = (0..7).inspect(|_| read.set(read.get() + 1));
        let mut chunks = batches(input, 3);
        assert_eq!(read.get(), 0);
        assert_eq!(chunks.next(), Some(vec![0, 1, 2]));
        assert_eq!(read.get(), 3);
        assert_eq!(chunks.next(), Some(vec![3, 4, 5]));
        assert_eq!(chunks.next(), Some(vec![6]));
        assert_eq!(chunks.next(), None);
    }
}
