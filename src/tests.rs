//! Tests that compare bitmaps with uncompressed arrays of bits.

use crate::encoding::Marker;
use crate::{Bitmap, Bitmap32, Bitmap64, Word};
use std::io::ErrorKind;

/// A small random number generator (SplitMix64).
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }

    fn flip(&mut self) -> bool {
        self.below(2) == 0
    }
}

/// Follows the algorithm of the specification, word by word.
fn canonical<W: Word>(bits: &[bool]) -> Vec<W> {
    let mut markers: Vec<(Marker, Vec<W>)> = Vec::new();
    for chunk in bits.chunks(W::BITS) {
        let mut word = 0u64;
        for (i, &bit) in chunk.iter().enumerate() {
            word |= u64::from(bit) << i;
        }
        let word = W::from_u64(word);
        let ones = word == !W::ZERO;
        if chunk.len() == W::BITS && (ones || word == W::ZERO) {
            match markers.last_mut() {
                Some((m, l)) if l.is_empty() && m.bit == ones && m.run < W::MAX_RUN => m.run += 1,
                _ => markers.push((
                    Marker {
                        bit: ones,
                        run: 1,
                        literals: 0,
                    },
                    vec![],
                )),
            }
        } else {
            match markers.last_mut() {
                Some((_, l)) if l.len() < W::MAX_LITERALS => l.push(word),
                _ => markers.push((Marker::default(), vec![word])),
            }
        }
    }
    if markers.is_empty() {
        return vec![W::ZERO];
    }
    let mut words = Vec::new();
    for (mut marker, literals) in markers {
        marker.literals = literals.len();
        words.push(marker.encode());
        words.extend(literals);
    }
    words
}

/// Checks the values of a bitmap, and that it is in the canonical form.
fn check<W: Word>(bitmap: &Bitmap<W>, bits: &[bool]) {
    assert_eq!(bitmap.bit_len(), bits.len());
    let expected = (0..bits.len()).filter(|&i| bits[i]);
    assert!(bitmap.iter().eq(expected.clone()));
    let count = expected.count();
    assert_eq!(bitmap.len(), count);
    assert_eq!(bitmap.is_empty(), count == 0);
    assert!(bitmap.as_words() == canonical::<W>(bits), "not canonical");
    let mut last = 0;
    let mut position = 0;
    while position < bitmap.words.len() {
        last = position;
        position += 1 + Marker::decode(bitmap.words[position]).literals;
    }
    assert_eq!(bitmap.last, last);
}

/// Appends random bits to a bitmap.
fn grow<W: Word>(r: &mut Random, bitmap: &mut Bitmap<W>, bits: &mut Vec<bool>) {
    let mut insert = |bits: &mut Vec<bool>, value: usize| {
        assert!(bitmap.insert(value));
        bits.resize(value, false);
        bits.push(true);
    };
    match r.below(4) {
        0 => insert(bits, bits.len() + r.below(3 * W::BITS)),
        1 => {
            let len = bits.len() + r.below(3) * W::BITS + r.below(W::BITS + 6);
            let bit = r.flip();
            bitmap.extend_to(len, bit);
            bits.resize(len, bit);
        }
        _ => {
            let gap = 1 + r.below(2) * r.below(9);
            for _ in 0..r.below(2 * W::BITS) {
                insert(bits, bits.len() + r.below(gap));
            }
        }
    }
}

fn random<W: Word>(r: &mut Random) -> (Bitmap<W>, Vec<bool>) {
    let (mut bitmap, mut bits) = (Bitmap::new(), Vec::new());
    for _ in 0..r.below(8) {
        grow(r, &mut bitmap, &mut bits);
    }
    (bitmap, bits)
}

fn apply<W: Word>(op: usize, x: &Bitmap<W>, y: &Bitmap<W>) -> Bitmap<W> {
    match op {
        0 => x & y,
        1 => x | y,
        2 => x ^ y,
        _ => x - y,
    }
}

fn combine(op: usize, x: &[bool], y: &[bool]) -> Vec<bool> {
    let get = |bits: &[bool], i| bits.get(i).copied().unwrap_or(false);
    (0..x.len().max(y.len()))
        .map(|i| match (op, get(x, i), get(y, i)) {
            (0, a, b) => a && b,
            (1, a, b) => a || b,
            (2, a, b) => a != b,
            (_, a, b) => a && !b,
        })
        .collect()
}

/// Changes a bit, and checks the returned value.
fn assign<W: Word>(bitmap: &mut Bitmap<W>, bits: &mut [bool], i: usize, bit: bool) {
    let changed = if bit {
        bitmap.insert(i)
    } else {
        bitmap.remove(i)
    };
    assert_eq!(changed, bits[i] != bit);
    bits[i] = bit;
    assert_eq!(bitmap.contains(i), bit);
}

fn random_operations<W: Word>() {
    for seed in 0..1500 {
        let r = &mut Random(seed);
        let (mut bitmap, mut bits) = random::<W>(r);
        check(&bitmap, &bits);
        for _ in 0..8 {
            match r.below(8) {
                op @ 0..4 => {
                    let (other, other_bits) = random::<W>(r);
                    let common = combine(0, &bits, &other_bits).contains(&true);
                    assert_eq!(bitmap.intersects(&other), common);
                    assert_eq!(other.intersects(&bitmap), common);
                    let different = combine(2, &bits, &other_bits).contains(&true);
                    assert_eq!(bitmap != other, different);
                    bitmap = apply(op, &bitmap, &other);
                    bits = combine(op, &bits, &other_bits);
                }
                4 => {
                    bitmap = !&bitmap;
                    bits.iter_mut().for_each(|bit| *bit = !*bit);
                }
                5 => grow(r, &mut bitmap, &mut bits),
                _ if bits.is_empty() => {}
                _ => {
                    // Change most of a word in place, in a random order.
                    let start = r.below(bits.len()) / W::BITS * W::BITS;
                    let (bit, keep) = (r.flip(), r.below(2 * W::BITS));
                    let (first, step) = (r.below(W::BITS), 1 + 2 * r.below(W::BITS / 2));
                    for k in 0..W::BITS {
                        let k = (first + k * step) % W::BITS;
                        if k != keep && start + k < bits.len() {
                            assign(&mut bitmap, &mut bits, start + k, bit);
                        }
                    }
                }
            }
            check(&bitmap, &bits);
        }
        for (i, &bit) in bits.iter().enumerate() {
            assert_eq!(bitmap.contains(i), bit);
        }
        assert!(!bitmap.contains(bits.len()));
        assert!(!bitmap.remove(bits.len()));

        let mut longer = bitmap.clone();
        longer.extend_to(bits.len() + r.below(200), false);
        assert_eq!(longer, bitmap);
        let copy = Bitmap::<W>::from_bytes(&bitmap.to_bytes().unwrap()).unwrap();
        check(&copy, &bits);
    }
}

#[test]
fn random_operations_32() {
    random_operations::<u32>();
}

#[test]
fn random_operations_64() {
    random_operations::<u64>();
}

/// Uses runs and blocks of literals that do not fit in a marker.
#[test]
fn full_markers() {
    const WORDS: [usize; 10] = [0, 1, 2, 32766, 32767, 32768, 65534, 65535, 65536, 65537];
    let block = |r: &mut Random, bitmap: &mut Bitmap32, bits: &mut Vec<bool>| {
        let (words, kind) = (WORDS[r.below(10)], r.below(3));
        for _ in 0..words {
            let start = bits.len();
            if kind == 2 {
                bitmap.insert(start + 1);
            }
            bitmap.extend_to(start + 32, kind == 1);
            bits.resize(start + 32, kind == 1);
            bits[start + 1] = kind != 0;
        }
    };
    for seed in 0..8 {
        let r = &mut Random(seed);
        let mut inputs = [(); 2].map(|_| (Bitmap32::new(), Vec::new()));
        for (bitmap, bits) in &mut inputs {
            for _ in 0..3 {
                block(r, bitmap, bits);
            }
            check(bitmap, bits);
        }
        let [(x, x_bits), (y, y_bits)] = inputs;
        let op = r.below(4);
        let (mut bitmap, mut bits) = (apply(op, &x, &y), combine(op, &x_bits, &y_bits));
        check(&bitmap, &bits);
        for word in [0, 32766, 32767, 32768, 65534, 65535, 65536] {
            if (word + 1) * 32 > bits.len() {
                continue;
            }
            for bit in [true, false] {
                for i in word * 32..(word + 1) * 32 {
                    assign(&mut bitmap, &mut bits, i, bit);
                }
                check(&bitmap, &bits);
            }
        }
        check(&!&!&bitmap, &bits);
    }
}

#[test]
fn reads_bitmaps_that_are_not_canonical() {
    // {3} with 200 bits, without compression, and with an unused bit set
    let words = [1 << 33, 8, 0, 3 << 33, 0, 0, 1 << 8];
    let bitmap = Bitmap64::from_words(200, &words, 3).unwrap();
    let mut bits = [false; 200];
    bits[3] = true;
    check(&bitmap, &bits);
}

/// Random changes to valid data must give an error or a canonical bitmap.
fn corrupted_data<W: Word>() {
    let r = &mut Random(7);
    let mut valid = 0;
    for _ in 0..30000 {
        let (bitmap, _) = random::<W>(r);
        let mut bytes = bitmap.to_bytes().unwrap();
        for _ in 0..1 + r.below(3) {
            let i = r.below(bytes.len());
            bytes[i] ^= 1 << r.below(8);
        }
        match Bitmap::<W>::from_bytes(&bytes) {
            Ok(result) if result.bit_len() < 1 << 16 => {
                let mut bits = vec![false; result.bit_len()];
                result.iter().for_each(|i| bits[i] = true);
                check(&result, &bits);
                valid += 1;
            }
            Ok(_) => {}
            Err(e) => assert!(matches!(
                e.kind(),
                ErrorKind::InvalidData | ErrorKind::UnexpectedEof
            )),
        }
    }
    assert!(valid > 1000);
}

#[test]
fn corrupted_data_32() {
    corrupted_data::<u32>();
}

#[test]
fn corrupted_data_64() {
    corrupted_data::<u64>();
}
