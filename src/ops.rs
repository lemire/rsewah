use crate::encoding::{Marker, fill};
use crate::{Bitmap, Word};
use std::ops::{BitAnd, BitOr, BitXor, Not, Sub};

macro_rules! operator {
    ($trait:ident, $method:ident, $doc:literal, $words:expr) => {
        #[doc = $doc]
        ///
        /// The length in bits of the result is that of the longest bitmap.
        impl<W: Word> $trait for &Bitmap<W> {
            type Output = Bitmap<W>;

            fn $method(self, other: Self) -> Bitmap<W> {
                merge(self, other, $words)
            }
        }
    };
}

operator!(BitAnd, bitand, "Returns the intersection.", |x, y| x & y);
operator!(BitOr, bitor, "Returns the union.", |x, y| x | y);
operator!(
    BitXor,
    bitxor,
    "Returns the values that are in exactly one of the bitmaps.",
    |x, y| x ^ y
);
operator!(
    Sub,
    sub,
    "Returns the values that are in the first bitmap, but not in the second one.",
    |x, y| x & !y
);

/// Returns the values smaller than [`bit_len`](Bitmap::bit_len) that are not in the
/// bitmap.
impl<W: Word> Not for &Bitmap<W> {
    type Output = Bitmap<W>;

    fn not(self) -> Bitmap<W> {
        let mut result = Bitmap::with_capacity(self.words.len() + 1);
        let mut words = Cursor::new(self);
        while words.load() {
            let n = words.available();
            if words.run > 0 {
                result.push_run(!words.bit, n);
            } else {
                result.push_block(&words, n as usize, !W::ZERO);
            }
            words.skip(n);
        }
        result.finish(self.bit_len);
        result
    }
}

impl<W: Word> Bitmap<W> {
    /// Whether the bitmaps have a value in common. Stops at the first one.
    pub fn intersects(&self, other: &Self) -> bool {
        let (mut x, mut y) = (Cursor::new(self), Cursor::new(other));
        while x.load() && y.load() {
            let n = x.available().min(y.available());
            let count = n as usize;
            let found = match (x.run > 0, y.run > 0) {
                (true, true) => x.bit && y.bit,
                (true, false) => x.bit && y.literals[..count].iter().any(|&w| w != W::ZERO),
                (false, true) => y.bit && x.literals[..count].iter().any(|&w| w != W::ZERO),
                (false, false) => {
                    let mut pairs = x.literals[..count].iter().zip(y.literals);
                    pairs.any(|(&a, &b)| a & b != W::ZERO)
                }
            };
            if found {
                return true;
            }
            x.skip(n);
            y.skip(n);
        }
        false
    }

    /// Appends the next `n` literals, XORed with `flip`.
    fn push_block(&mut self, from: &Cursor<'_, W>, n: usize, flip: W) {
        let mut literals = &from.literals[..n];
        let mut last = None;
        // Only the very last literal of a bitmap can be 0 or !0.
        if from.rest.is_empty() && n == from.literals.len() {
            if let Some((&word, others)) = literals.split_last() {
                literals = others;
                last = Some(word ^ flip);
            }
        }
        self.push_literals(literals, flip);
        if let Some(word) = last {
            self.push_word(word);
        }
    }

    /// Appends the result of an operation between literals and a run, given the
    /// results for the words 0 and `!0`.
    fn push_merged(&mut self, from: &Cursor<'_, W>, n: u64, zeros: W, ones: W) {
        if zeros == ones {
            self.push_run(zeros != W::ZERO, n);
        } else {
            self.push_block(from, n as usize, zeros);
        }
    }
}

/// Applies a bitwise operation to each pair of words.
fn merge<W: Word>(a: &Bitmap<W>, b: &Bitmap<W>, op: impl Fn(W, W) -> W) -> Bitmap<W> {
    let mut result = Bitmap::with_capacity(a.words.len().max(b.words.len()) + 1);
    let (mut x, mut y) = (Cursor::new(a), Cursor::new(b));
    loop {
        // A bitmap that has no more words is followed by zeros.
        match (x.load(), y.load()) {
            (true, true) => {}
            (true, false) => y.load_zeros(x.available()),
            (false, true) => x.load_zeros(y.available()),
            (false, false) => break,
        }
        let n = x.available().min(y.available());
        let (zeros, ones) = (W::ZERO, !W::ZERO);
        match (x.run > 0, y.run > 0) {
            (true, true) => {
                let word = op(fill(x.bit), fill(y.bit));
                result.push_run(word != W::ZERO, n);
            }
            (true, false) => {
                let run = fill(x.bit);
                result.push_merged(&y, n, op(run, zeros), op(run, ones));
            }
            (false, true) => {
                let run = fill(y.bit);
                result.push_merged(&x, n, op(zeros, run), op(ones, run));
            }
            (false, false) => {
                let n = n as usize;
                for (&a, &b) in x.literals[..n].iter().zip(&y.literals[..n]) {
                    result.push_word(op(a, b));
                }
            }
        }
        x.skip(n);
        y.skip(n);
    }
    result.finish(a.bit_len.max(b.bit_len));
    result
}

/// Reads the words of a bitmap: those of a run, then literals.
struct Cursor<'a, W> {
    /// The markers that we have not read yet.
    rest: &'a [W],
    bit: bool,
    run: u64,
    literals: &'a [W],
}

impl<'a, W: Word> Cursor<'a, W> {
    fn new(bitmap: &'a Bitmap<W>) -> Self {
        Cursor {
            rest: &bitmap.words,
            bit: false,
            run: 0,
            literals: &[],
        }
    }

    /// Reads the next marker if there is no word left from the current one. Returns
    /// whether there are words left.
    fn load(&mut self) -> bool {
        while self.run == 0 && self.literals.is_empty() {
            let Some((&first, others)) = self.rest.split_first() else {
                return false;
            };
            let marker = Marker::decode(first);
            (self.bit, self.run) = (marker.bit, marker.run);
            (self.literals, self.rest) = others.split_at(marker.literals);
        }
        true
    }

    fn load_zeros(&mut self, n: u64) {
        (self.bit, self.run) = (false, n);
    }

    /// Returns how many words we can process at once.
    fn available(&self) -> u64 {
        if self.run > 0 {
            self.run
        } else {
            self.literals.len() as u64
        }
    }

    /// Moves forward by `n` words, among those available.
    fn skip(&mut self, n: u64) {
        if self.run > 0 {
            self.run -= n;
        } else {
            self.literals = &self.literals[n as usize..];
        }
    }
}
