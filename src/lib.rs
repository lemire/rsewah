//! Compressed bitmaps, also known as bitsets, in the EWAH format. This crate can
//! read and write the files of JavaEWAH and the EWAH bitmaps of Git.
//!
//! A bitmap is a set of integers:
//!
//! ```
//! use rsewah::Bitmap64;
//!
//! let a = Bitmap64::from([1, 2, 3, 1000]);
//! let mut b = Bitmap64::from([2, 1000]);
//! b.insert(5000);
//!
//! assert_eq!(&a & &b, Bitmap64::from([2, 1000]));
//! assert_eq!(&a | &b, Bitmap64::from([1, 2, 3, 1000, 5000]));
//! assert_eq!(&a ^ &b, Bitmap64::from([1, 3, 5000]));
//! assert_eq!(&a - &b, Bitmap64::from([1, 3]));
//! assert_eq!(a.iter().sum::<usize>(), 1006);
//! ```
//!
//! The format uses either 64-bit words ([`Bitmap64`]) or 32-bit words
//! ([`Bitmap32`]). Both have the same methods. Prefer 64-bit words unless you need
//! the 32-bit format: they are usually faster, whereas 32-bit words may use less
//! memory.
//!
//! Bitmaps are fast to combine and to iterate over, and inserting values in
//! increasing order is fast. Changing or checking a value inside the bitmap
//! requires a search through the compressed words.
//!
//! Bitmaps are always stored in the [canonical
//! form](https://github.com/lemire/ewah_format): for a given length in bits, a set
//! of values has exactly one representation.

mod bitmap;
mod encoding;
mod iter;
mod ops;
mod serialization;
#[cfg(test)]
mod tests;

pub use bitmap::{Bitmap, Bitmap32, Bitmap64};
pub use encoding::Word;
pub use iter::Iter;
