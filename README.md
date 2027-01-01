# rsewah

[![CI](https://github.com/lemire/rsewah/actions/workflows/ci.yml/badge.svg)](https://github.com/lemire/rsewah/actions/workflows/ci.yml)

Compressed bitmaps (bitsets) in Rust, in the [EWAH format](https://github.com/lemire/ewah_format).

- 64-bit and 32-bit formats, with the same API
- Reads and writes the files of [JavaEWAH](https://github.com/lemire/javaewah), and the EWAH
  bitmaps of Git
- No dependencies, no `unsafe`

## Install

You need Rust 1.85 or better.

    cargo add rsewah

## Usage

```rust
use rsewah::Bitmap64;

fn main() {
    let a = Bitmap64::from([1, 2, 3, 1000]);
    let mut b = Bitmap64::from([2, 1000]);
    b.insert(5000);

    println!("{:?}", &a & &b); // {2, 1000}
    println!("{:?}", &a | &b); // {1, 2, 3, 1000, 5000}
    println!("{:?}", &a ^ &b); // {1, 3, 5000}
    println!("{:?}", &a - &b); // {1, 3}

    for value in &a {
        println!("{value}");
    }
}
```

| | |
|---|---|
| Create | `new`, `from` an array, `collect` from an iterator |
| Modify | `insert`, `remove`, `extend`, `extend_to` |
| Query | `contains`, `len`, `is_empty`, `iter`, `==`, `intersects`, `bit_len`, `size_in_bytes`, `as_words` |
| Combine (returns a new bitmap) | `&`, `\|`, `^`, `-`, `!`, on references |
| Store | `write_to`, `read_from`, `to_bytes`, `from_bytes` |

See the [documentation](https://docs.rs/rsewah).

### Good to know

- **Add values in increasing order** if you can: it takes constant time per value. `contains`,
  `remove`, and `insert` with smaller values search through the compressed words.
- **A bitmap has a length in bits**, `bit_len`, which is one more than the largest value that was
  ever inserted, unless you call `extend_to`. It matters for `!`, which goes up to that length.
- **Use the same word size** to read a file as to write it: the file does not say which one it uses.
  Prefer 64-bit words unless you need the 32-bit format.

## When to use EWAH

EWAH works well when bits come in long runs of zeros or ones, and when you mostly combine bitmaps
and iterate over them. If you need fast random access,
[Roaring bitmaps](https://github.com/RoaringBitmap/roaring-rs) are often a better choice.

## Canonical form

For a given length, a set of values always has the same representation, whatever the operations
that led to it. The [specification](https://github.com/lemire/ewah_format) has the details, and its
test vectors are part of the tests of this library. Bitmaps written by older libraries may not
be in that form: they are converted when you read them.

## Other implementations

EWAH is also available in other languages:

- C++: [EWAHBoolArray](https://github.com/lemire/EWAHBoolArray)
- C: [cewah](https://github.com/lemire/cewah)
- Java: [JavaEWAH](https://github.com/lemire/javaewah)
- C#: [CSharpEWAH](https://github.com/lemire/csharpewah)
- Go: [goewah](https://github.com/lemire/goewah)
- Python: [pyewah](https://github.com/lemire/pyewah)

The format is specified at [ewah_format](https://github.com/lemire/ewah_format), with test vectors.

## Testing

    cargo test
    cargo bench

## License

Apache License 2.0
