use crate::Bitmap;
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not, Shl, Shr};

mod sealed {
    pub trait Sealed {}
    impl Sealed for u32 {}
    impl Sealed for u64 {}
}

/// The type of the words of a bitmap: `u32` or `u64`.
pub trait Word:
    sealed::Sealed
    + Copy
    + Eq
    + std::fmt::LowerHex
    + Not<Output = Self>
    + BitAnd<Output = Self>
    + BitOr<Output = Self>
    + BitXor<Output = Self>
    + BitAndAssign
    + BitOrAssign
    + BitXorAssign
    + Shl<usize, Output = Self>
    + Shr<usize, Output = Self>
{
    #[doc(hidden)]
    const BITS: usize;
    #[doc(hidden)]
    const ZERO: Self;
    #[doc(hidden)]
    const MAX_RUN: u64 = (1 << (Self::BITS / 2)) - 1;
    #[doc(hidden)]
    const MAX_LITERALS: usize = (1 << (Self::BITS / 2 - 1)) - 1;

    #[doc(hidden)]
    fn to_u64(self) -> u64;
    /// Keeps the least significant bits.
    #[doc(hidden)]
    fn from_u64(value: u64) -> Self;
}

impl Word for u32 {
    const BITS: usize = 32;
    const ZERO: Self = 0;

    fn to_u64(self) -> u64 {
        self.into()
    }

    fn from_u64(value: u64) -> Self {
        value as u32
    }
}

impl Word for u64 {
    const BITS: usize = 64;
    const ZERO: Self = 0;

    fn to_u64(self) -> u64 {
        self
    }

    fn from_u64(value: u64) -> Self {
        value
    }
}

/// A marker stands for a run of words equal to 0 or `!0`, followed by literal
/// words. From the least significant bit, it is stored as the running bit, the
/// run length (half the bits), and the number of literal words.
#[derive(Clone, Copy, Default)]
pub(crate) struct Marker {
    pub bit: bool,
    pub run: u64,
    pub literals: usize,
}

impl Marker {
    pub fn decode<W: Word>(word: W) -> Self {
        let word = word.to_u64();
        Marker {
            bit: word & 1 != 0,
            run: (word >> 1) & W::MAX_RUN,
            literals: (word >> (W::BITS / 2 + 1)) as usize,
        }
    }

    pub fn encode<W: Word>(self) -> W {
        let literals = (self.literals as u64) << (W::BITS / 2 + 1);
        W::from_u64(u64::from(self.bit) | self.run << 1 | literals)
    }
}

/// Returns a word with all bits equal to `bit`.
pub(crate) fn fill<W: Word>(bit: bool) -> W {
    if bit { !W::ZERO } else { W::ZERO }
}

/// Returns a word with its first `n` bits set, for `n` from 1 to the word size.
pub(crate) fn low_bits<W: Word>(n: usize) -> W {
    !W::ZERO >> (W::BITS - n)
}

/// Returns a word with one bit set.
pub(crate) fn single_bit<W: Word>(position: usize) -> W {
    W::from_u64(1 << position)
}

/// Whether a word is 0 or `!0`.
pub(crate) fn is_clean<W: Word>(word: W) -> bool {
    word == W::ZERO || word == !W::ZERO
}

/// These methods append words without changing the length of the bitmap.
impl<W: Word> Bitmap<W> {
    pub(crate) fn last_marker(&self) -> Marker {
        Marker::decode(self.words[self.last])
    }

    fn set_last_marker(&mut self, marker: Marker) {
        self.words[self.last] = marker.encode();
    }

    fn start_marker(&mut self) -> Marker {
        self.last = self.words.len();
        self.words.push(W::ZERO);
        Marker::default()
    }

    /// Returns the last marker if it has room for a literal, or a new one.
    fn marker_for_literal(&mut self) -> Marker {
        let marker = self.last_marker();
        if marker.literals == W::MAX_LITERALS {
            return self.start_marker();
        }
        marker
    }

    /// Appends `n` words with all bits equal to `bit`.
    pub(crate) fn push_run(&mut self, bit: bool, mut n: u64) {
        while n > 0 {
            let mut marker = self.last_marker();
            if marker.literals > 0
                || marker.run == W::MAX_RUN
                || (marker.run > 0 && marker.bit != bit)
            {
                marker = self.start_marker();
            }
            let added = n.min(W::MAX_RUN - marker.run);
            marker.bit = bit;
            marker.run += added;
            self.set_last_marker(marker);
            n -= added;
        }
    }

    /// Appends a word as a literal, even if it is 0 or `!0`.
    pub(crate) fn push_literal(&mut self, word: W) {
        let mut marker = self.marker_for_literal();
        marker.literals += 1;
        self.set_last_marker(marker);
        self.words.push(word);
    }

    /// Appends each word, XORed with `flip`, as a literal.
    pub(crate) fn push_literals(&mut self, mut words: &[W], flip: W) {
        while !words.is_empty() {
            let mut marker = self.marker_for_literal();
            let added = words.len().min(W::MAX_LITERALS - marker.literals);
            marker.literals += added;
            self.set_last_marker(marker);
            let (now, later) = words.split_at(added);
            if flip == W::ZERO {
                self.words.extend_from_slice(now);
            } else {
                self.words.extend(now.iter().map(|&word| word ^ flip));
            }
            words = later;
        }
    }

    /// Appends a complete word.
    pub(crate) fn push_word(&mut self, word: W) {
        if is_clean(word) {
            self.push_run(word != W::ZERO, 1);
        } else {
            self.push_literal(word);
        }
    }

    /// Appends the words of a marker, given with its literals.
    pub(crate) fn push_marker(&mut self, words: &[W]) {
        let marker = Marker::decode(words[0]);
        self.push_run(marker.bit, marker.run);
        self.push_literals(&words[1..], W::ZERO);
    }

    /// Whether the first word of a marker could be stored with the last marker.
    pub(crate) fn can_extend_with(&self, next: Marker) -> bool {
        let last = self.last_marker();
        if next.run == 0 {
            return last.literals < W::MAX_LITERALS;
        }
        last.literals == 0 && (last.run == 0 || (last.bit == next.bit && last.run < W::MAX_RUN))
    }

    /// Moves the last literal word to a run if it is 0 or `!0`. The last word must
    /// be complete.
    pub(crate) fn pack_last(&mut self) {
        let mut marker = self.last_marker();
        if marker.literals == 0 {
            return;
        }
        let word = self.words[self.words.len() - 1];
        if is_clean(word) {
            self.words.pop();
            marker.literals -= 1;
            self.set_last_marker(marker);
            self.push_run(word != W::ZERO, 1);
        }
    }

    /// Sets the length of a bitmap whose words were all appended as if they were
    /// complete. A partial last word is made a literal, without its unused bits.
    pub(crate) fn finish(&mut self, bit_len: usize) {
        self.bit_len = bit_len;
        let used = bit_len % W::BITS;
        if used == 0 {
            return;
        }
        let mask = low_bits(used);
        let mut marker = self.last_marker();
        if marker.literals > 0 {
            *self.last_word() &= mask;
            return;
        }
        // The last word is in a run.
        let word = fill::<W>(marker.bit) & mask;
        if marker.run > 1 {
            marker.run -= 1;
            self.set_last_marker(marker);
        } else if self.last == 0 {
            self.words[0] = W::ZERO;
        } else {
            // The marker is no longer needed.
            self.words.pop();
            let mut position = 0;
            while position < self.words.len() {
                self.last = position;
                position += 1 + self.last_marker().literals;
            }
        }
        self.push_literal(word);
    }

    pub(crate) fn last_word(&mut self) -> &mut W {
        let position = self.words.len() - 1;
        &mut self.words[position]
    }
}
