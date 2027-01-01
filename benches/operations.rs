//! Run with `cargo bench`.

use rsewah::{Bitmap, Word};
use std::hint::black_box;
use std::time::{Duration, Instant};

/// Prints the median time.
fn measure<T>(name: &str, f: impl Fn() -> T) {
    let start = Instant::now();
    let mut times = Vec::new();
    while times.len() < 5 || start.elapsed() < Duration::from_millis(300) {
        let before = Instant::now();
        black_box(f());
        times.push(before.elapsed());
    }
    times.sort();
    let median = times[times.len() / 2].as_secs_f64() * 1e6;
    println!("{name:<24}{median:>12.1} us");
}

fn bitmap<W: Word>(seed: &mut u64, gap: usize, bit_len: usize) -> Bitmap<W> {
    let mut bitmap = Bitmap::new();
    let mut value = 0;
    loop {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        value += 1 + (*seed >> 33) as usize % gap;
        if value >= bit_len {
            bitmap.extend_to(bit_len, false);
            return bitmap;
        }
        bitmap.insert(value);
    }
}

fn run<W: Word>(bits: usize) {
    println!("{bits}-bit words");
    let (seed, bit_len) = (&mut 1, 50_000 * bits);
    let [sparse1, sparse2] = [2000, 2000].map(|gap| bitmap::<W>(seed, gap, bit_len));
    let [dense1, dense2] = [4, 4].map(|gap| bitmap::<W>(seed, gap, bit_len));
    measure("sparse & sparse", || &sparse1 & &sparse2);
    measure("sparse | sparse", || &sparse1 | &sparse2);
    measure("sparse ^ dense", || &sparse1 ^ &dense1);
    measure("dense & dense", || &dense1 & &dense2);
    measure("dense - sparse", || &dense1 - &sparse1);
    measure("!dense", || !&dense1);
    measure("sparse len", || sparse1.len());
    measure("sparse iterate", || sparse1.iter().sum::<usize>());
    measure("dense iterate", || dense1.iter().sum::<usize>());
    measure("insert, increasing", || {
        (0..100_000).map(|i| 3 * i).collect::<Bitmap<W>>()
    });
    measure("insert, decreasing", || {
        (0..20_000).rev().map(|i| 3 * i).collect::<Bitmap<W>>()
    });
    println!();
}

fn main() {
    run::<u32>(32);
    run::<u64>(64);
}
