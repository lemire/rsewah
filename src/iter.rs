use crate::encoding::Marker;
use crate::{Bitmap, Word};
use std::iter::FusedIterator;
use std::ops::Range;

/// An iterator over the values of a bitmap, in increasing order.
#[derive(Clone, Debug)]
pub struct Iter<'a, W> {
    /// The markers that we have not read yet.
    rest: &'a [W],
    /// The values from the current run of ones.
    run: Range<usize>,
    /// The literal words that we have not read yet.
    literals: &'a [W],
    /// The bits that we have not returned yet from the current literal word.
    word: u64,
    /// The value of the first bit of the current literal word.
    base: usize,
    /// The value of the first bit of the next word.
    next_base: usize,
}

impl<'a, W: Word> Iter<'a, W> {
    pub(crate) fn new(words: &'a [W]) -> Self {
        Iter {
            rest: words,
            run: 0..0,
            literals: &[],
            word: 0,
            base: 0,
            next_base: 0,
        }
    }
}

impl<W: Word> Iterator for Iter<'_, W> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        loop {
            if self.word != 0 {
                let value = self.base + self.word.trailing_zeros() as usize;
                self.word &= self.word - 1;
                return Some(value);
            }
            if let Some(value) = self.run.next() {
                return Some(value);
            }
            if let Some((word, literals)) = self.literals.split_first() {
                self.word = word.to_u64();
                self.literals = literals;
                self.base = self.next_base;
                self.next_base += W::BITS;
                continue;
            }
            let (&first, others) = self.rest.split_first()?;
            let marker = Marker::decode(first);
            (self.literals, self.rest) = others.split_at(marker.literals);
            let start = self.next_base;
            self.next_base += marker.run as usize * W::BITS;
            if marker.bit {
                self.run = start..self.next_base;
            }
        }
    }
}

impl<W: Word> FusedIterator for Iter<'_, W> {}

impl<'a, W: Word> IntoIterator for &'a Bitmap<W> {
    type Item = usize;
    type IntoIter = Iter<'a, W>;

    fn into_iter(self) -> Iter<'a, W> {
        self.iter()
    }
}
