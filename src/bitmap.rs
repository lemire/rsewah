use crate::encoding::{Marker, fill, is_clean, low_bits, single_bit};
use crate::{Iter, Word};
use std::fmt;

/// A compressed set of integers.
///
/// Two bitmaps are equal if they contain the same values, even if their lengths in
/// bits differ.
#[derive(Clone)]
pub struct Bitmap<W: Word> {
    /// Markers, each followed by its literal words, in the canonical form. There is
    /// always at least one marker.
    pub(crate) words: Vec<W>,
    /// The position of the last marker.
    pub(crate) last: usize,
    pub(crate) bit_len: usize,
}

/// A bitmap in the 32-bit format.
pub type Bitmap32 = Bitmap<u32>;

/// A bitmap in the 64-bit format.
pub type Bitmap64 = Bitmap<u64>;

/// Where to find a word.
struct Location {
    /// The position of the previous marker.
    previous: Option<usize>,
    /// The position of the marker.
    position: usize,
    /// The index of the word among those of the marker: its run, then its literals.
    index: usize,
}

impl<W: Word> Bitmap<W> {
    /// Creates an empty bitmap.
    pub fn new() -> Self {
        Self::with_capacity(1)
    }

    pub(crate) fn with_capacity(words: usize) -> Self {
        let mut buffer = Vec::with_capacity(words);
        buffer.push(W::ZERO);
        Bitmap {
            words: buffer,
            last: 0,
            bit_len: 0,
        }
    }

    /// Returns the number of values in the bitmap.
    pub fn len(&self) -> usize {
        let mut count = 0;
        for (marker, literals) in self.markers() {
            if marker.bit {
                count += marker.run as usize * W::BITS;
            }
            for word in literals {
                count += word.to_u64().count_ones() as usize;
            }
        }
        count
    }

    /// Whether the bitmap contains no value.
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    /// Returns the number of bits in the bitmap, whether they are set or not. All
    /// values are smaller than this number.
    pub fn bit_len(&self) -> usize {
        self.bit_len
    }

    /// Returns the number of bytes used by the compressed words.
    pub fn size_in_bytes(&self) -> usize {
        size_of_val(self.words.as_slice())
    }

    /// Returns the compressed words, as specified in the [EWAH
    /// format](https://github.com/lemire/ewah_format).
    pub fn as_words(&self) -> &[W] {
        &self.words
    }

    /// Whether the bitmap contains a value. The running time depends on the
    /// compressed size of the bitmap: use [`iter`](Self::iter) to visit many values.
    pub fn contains(&self, value: usize) -> bool {
        if value >= self.bit_len {
            return false;
        }
        let Location {
            position, index, ..
        } = self.locate(value);
        let marker = Marker::decode(self.words[position]);
        if (index as u64) < marker.run {
            return marker.bit;
        }
        let word = self.words[position + 1 + index - marker.run as usize];
        word & single_bit(value % W::BITS) != W::ZERO
    }

    /// Returns an iterator over the values, in increasing order.
    pub fn iter(&self) -> Iter<'_, W> {
        Iter::new(&self.words)
    }

    /// Adds a value, and makes the bitmap longer if needed. Returns whether the
    /// value is new. Adding values in increasing order takes constant time per
    /// value.
    pub fn insert(&mut self, value: usize) -> bool {
        if value < self.bit_len {
            return self.update(value, true);
        }
        let (word, bit) = (value / W::BITS, single_bit(value % W::BITS));
        let words = self.bit_len.div_ceil(W::BITS);
        if word >= words {
            self.pack_last(); // the last word is now complete
            self.push_run(false, (word - words) as u64);
            self.push_literal(bit);
        } else {
            *self.last_word() |= bit;
        }
        self.bit_len = value + 1;
        if self.bit_len % W::BITS == 0 {
            self.pack_last();
        }
        true
    }

    /// Removes a value. Returns whether the bitmap contained it.
    pub fn remove(&mut self, value: usize) -> bool {
        value < self.bit_len && self.update(value, false)
    }

    /// Appends bits equal to `bit` until the bitmap has the given length in bits.
    /// Does nothing if the bitmap is already that long.
    pub fn extend_to(&mut self, bit_len: usize, bit: bool) {
        if bit_len <= self.bit_len {
            return;
        }
        let used = self.bit_len % W::BITS;
        if used != 0 {
            // Fill the last word.
            let added = (W::BITS - used).min(bit_len - self.bit_len);
            if bit {
                *self.last_word() |= low_bits::<W>(added) << used;
            }
            self.bit_len += added;
            if self.bit_len % W::BITS == 0 {
                self.pack_last();
            }
        }
        if self.bit_len < bit_len {
            self.push_run(bit, (bit_len / W::BITS - self.bit_len / W::BITS) as u64);
            let used = bit_len % W::BITS;
            if used != 0 {
                self.push_literal(fill::<W>(bit) & low_bits(used));
            }
            self.bit_len = bit_len;
        }
    }

    /// Iterates over the markers and their literal words.
    fn markers(&self) -> impl Iterator<Item = (Marker, &[W])> {
        let mut rest = self.words.as_slice();
        std::iter::from_fn(move || {
            let (&first, others) = rest.split_first()?;
            let marker = Marker::decode(first);
            let (literals, next) = others.split_at(marker.literals);
            rest = next;
            Some((marker, literals))
        })
    }

    fn locate(&self, value: usize) -> Location {
        let mut location = Location {
            previous: None,
            position: 0,
            index: value / W::BITS,
        };
        loop {
            let marker = Marker::decode(self.words[location.position]);
            if (location.index as u64) < marker.run + marker.literals as u64 {
                return location;
            }
            location.index -= marker.run as usize + marker.literals;
            location.previous = Some(location.position);
            location.position += 1 + marker.literals;
        }
    }

    /// Changes a bit of the bitmap. Returns whether it was different.
    fn update(&mut self, value: usize, bit: bool) -> bool {
        let location = self.locate(value);
        let marker = Marker::decode(self.words[location.position]);
        let mask = single_bit(value % W::BITS);
        if (location.index as u64) < marker.run {
            if marker.bit == bit {
                return false;
            }
            self.replace(location, fill::<W>(marker.bit) ^ mask);
            return true;
        }
        let position = location.position + 1 + location.index - marker.run as usize;
        let old = self.words[position];
        if (old & mask != W::ZERO) == bit {
            return false;
        }
        let word = old ^ mask;
        let partial = position == self.words.len() - 1 && self.bit_len % W::BITS != 0;
        if !is_clean(word) || partial {
            self.words[position] = word;
        } else {
            self.replace(location, word);
        }
        true
    }

    /// Replaces a complete word that moves from a run to a literal, or the other way
    /// around. We rewrite the markers that are affected: that of the word, the
    /// previous one if the word is the first, and the next ones as long as they can
    /// be merged.
    fn replace(&mut self, location: Location, word: W) {
        let Location {
            previous,
            position,
            index,
        } = location;
        let mut packed = Self::new();
        let mut start = position;
        if let (0, Some(previous)) = (index, previous) {
            start = previous;
            packed.push_marker(&self.words[previous..position]);
        }
        let marker = Marker::decode(self.words[position]);
        let mut end = position + 1 + marker.literals;
        let literals = &self.words[position + 1..end];
        let index = index as u64;
        if index < marker.run {
            packed.push_run(marker.bit, index);
            packed.push_word(word);
            packed.push_run(marker.bit, marker.run - index - 1);
            packed.push_literals(literals, W::ZERO);
        } else {
            let index = (index - marker.run) as usize;
            packed.push_run(marker.bit, marker.run);
            packed.push_literals(&literals[..index], W::ZERO);
            packed.push_word(word);
            packed.push_literals(&literals[index + 1..], W::ZERO);
        }
        while let Some(&next) = self.words.get(end) {
            let next = Marker::decode(next);
            if !packed.can_extend_with(next) {
                break;
            }
            let next_end = end + 1 + next.literals;
            packed.push_marker(&self.words[end..next_end]);
            end = next_end;
        }
        self.last = if end == self.words.len() {
            start + packed.last
        } else {
            self.last + packed.words.len() - (end - start)
        };
        self.words.splice(start..end, packed.words);
    }
}

impl<W: Word> Default for Bitmap<W> {
    fn default() -> Self {
        Self::new()
    }
}

impl<W: Word> PartialEq for Bitmap<W> {
    fn eq(&self, other: &Self) -> bool {
        if self.bit_len == other.bit_len {
            return self.words == other.words; // the form is canonical
        }
        (self ^ other).is_empty()
    }
}

impl<W: Word> Eq for Bitmap<W> {}

impl<W: Word> fmt::Debug for Bitmap<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self).finish()
    }
}

/// Adds the values to the bitmap. It is faster if they are in increasing order.
impl<W: Word> Extend<usize> for Bitmap<W> {
    fn extend<I: IntoIterator<Item = usize>>(&mut self, values: I) {
        for value in values {
            self.insert(value);
        }
    }
}

/// It is faster if the values are in increasing order.
impl<W: Word> FromIterator<usize> for Bitmap<W> {
    fn from_iter<I: IntoIterator<Item = usize>>(values: I) -> Self {
        let mut bitmap = Self::new();
        bitmap.extend(values);
        bitmap
    }
}

impl<W: Word, const N: usize> From<[usize; N]> for Bitmap<W> {
    fn from(values: [usize; N]) -> Self {
        values.into_iter().collect()
    }
}
