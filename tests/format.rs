//! Compatibility with the specification and with JavaEWAH.

use rsewah::{Bitmap, Bitmap32, Bitmap64, Word};
use std::io::ErrorKind;

/// Uses the vectors from https://github.com/lemire/ewah_format.
fn vectors<W: Word>(json: &str) {
    let file: serde_json::Value = serde_json::from_str(json).unwrap();
    let vectors = file["vectors"].as_array().unwrap();
    assert!(!vectors.is_empty());
    for vector in vectors {
        let number = |value: &serde_json::Value| value.as_u64().unwrap() as usize;
        let mut bitmap = Bitmap::<W>::new();
        for range in vector["ones"].as_array().unwrap() {
            bitmap.extend_to(number(&range[0]), false);
            bitmap.extend_to(number(&range[1]), true);
        }
        bitmap.extend_to(number(&vector["size"]), false);
        let words: Vec<String> = bitmap
            .as_words()
            .iter()
            .map(|w| format!("{w:#x}"))
            .collect();
        let expected = vector["words"].as_array().unwrap();
        assert!(words.iter().eq(expected), "{}: {words:?}", vector["name"]);
        assert_eq!(bitmap.bit_len(), number(&vector["size"]));
    }
}

#[test]
fn vectors_32() {
    vectors::<u32>(include_str!("../testdata/ewah32.json"));
}

#[test]
fn vectors_64() {
    vectors::<u64>(include_str!("../testdata/ewah64.json"));
}

fn java<W: Word>(data: &[u8]) {
    let mut expected = Bitmap::<W>::from([1, 2, 3, 1000, 1001, 5000]);
    expected.extend_to(6000, true);
    expected.extend_to(7001, false);
    let bitmap = Bitmap::<W>::from_bytes(data).unwrap();
    assert_eq!(bitmap, expected);
    assert_eq!(bitmap.bit_len(), 7001);
    assert_eq!(expected.to_bytes().unwrap(), data);
}

#[test]
fn java_32() {
    java::<u32>(include_bytes!("../testdata/java32.bin"));
}

#[test]
fn java_64() {
    java::<u64>(include_bytes!("../testdata/java64.bin"));
}

#[test]
fn several_bitmaps_in_a_stream() {
    let bitmaps = [vec![], vec![1, 2, 300], vec![100_000]].map(Bitmap32::from_iter);
    let mut stream = Vec::new();
    for bitmap in &bitmaps {
        bitmap.write_to(&mut stream).unwrap();
    }
    let mut reader = stream.as_slice();
    for bitmap in &bitmaps {
        assert_eq!(&Bitmap32::read_from(&mut reader).unwrap(), bitmap);
    }
    assert!(reader.is_empty());
}

#[test]
fn invalid_data() {
    let good = Bitmap64::from([3, 700, 701]).to_bytes().unwrap();
    for n in 0..good.len() {
        let error = Bitmap64::from_bytes(&good[..n]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
    }
    let change = |position: usize, byte| {
        let mut data = good.clone();
        data[position] = byte;
        data
    };
    for data in [
        [good.as_slice(), &[0]].concat(), // extra byte
        change(0, 0xff),                  // negative length
        change(2, 0),                     // wrong length
        change(8, 0x70),                  // too many literals
        change(good.len() - 1, 1),        // wrong position of the last marker
    ] {
        let error = Bitmap64::from_bytes(&data).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
    }
}

#[test]
fn large_values() {
    let big = 1 << 31;
    let bitmap = Bitmap64::from([1, big]);
    assert!(bitmap.contains(big) && !bitmap.contains(big - 1));
    assert_eq!(bitmap.len(), 2);
    assert!(bitmap.size_in_bytes() <= 64);
    assert_eq!(
        bitmap.to_bytes().unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn common_traits() {
    let mut bitmap: Bitmap64 = [5, 1, 100, 5].into_iter().collect();
    assert_eq!(format!("{bitmap:?}"), "{1, 5, 100}");
    bitmap.extend([7]);
    let mut values = Vec::new();
    for value in &bitmap {
        values.push(value);
    }
    assert_eq!(values, [1, 5, 7, 100]);
    assert_eq!(Bitmap64::default(), Bitmap64::new());
}
