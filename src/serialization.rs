use crate::encoding::Marker;
use crate::{Bitmap, Word};
use std::io::{self, Error, ErrorKind, Read, Write};

/// The format is that of JavaEWAH, in big-endian order: the length in bits, the
/// number of words, the words, and the position of the last marker. All are 32-bit
/// integers, except for the words in the 64-bit format.
impl<W: Word> Bitmap<W> {
    /// Returns the serialized bitmap. Fails if it has 2<sup>31</sup> bits or more.
    pub fn to_bytes(&self) -> io::Result<Vec<u8>> {
        let bit_len = i32::try_from(self.bit_len)
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "the bitmap is too long"))?;
        let mut bytes = Vec::with_capacity(12 + self.size_in_bytes());
        bytes.extend(bit_len.to_be_bytes());
        bytes.extend((self.words.len() as u32).to_be_bytes());
        for word in &self.words {
            bytes.extend(&word.to_u64().to_be_bytes()[8 - W::BITS / 8..]);
        }
        bytes.extend((self.last as u32).to_be_bytes());
        Ok(bytes)
    }

    /// Reads a serialized bitmap. Fails if there is anything after it.
    pub fn from_bytes(mut bytes: &[u8]) -> io::Result<Self> {
        let bitmap = Self::read_from(&mut bytes)?;
        if !bytes.is_empty() {
            return Err(invalid("there is data after the bitmap"));
        }
        Ok(bitmap)
    }

    /// Writes the serialized bitmap. Fails if it has 2<sup>31</sup> bits or more.
    pub fn write_to(&self, mut writer: impl Write) -> io::Result<()> {
        writer.write_all(&self.to_bytes()?)
    }

    /// Reads a serialized bitmap. It stops at the end of the bitmap, so that you can
    /// read several bitmaps from the same reader. It is safe to read untrusted data.
    pub fn read_from(mut reader: impl Read) -> io::Result<Self> {
        let bit_len = read_u32(&mut reader)?;
        if i32::try_from(bit_len).is_err() {
            return Err(invalid("the length is negative"));
        }
        let word_bytes = W::BITS / 8;
        let expected = u64::from(read_u32(&mut reader)?) * word_bytes as u64;
        // Do not trust the number of words: this only allocates memory for the data
        // that we get.
        let mut bytes = Vec::new();
        reader.by_ref().take(expected).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != expected {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let words: Vec<W> = bytes
            .chunks_exact(word_bytes)
            .map(|chunk| {
                W::from_u64(
                    chunk
                        .iter()
                        .fold(0, |word, &byte| word << 8 | u64::from(byte)),
                )
            })
            .collect();
        let last = read_u32(&mut reader)?;
        Self::from_words(bit_len as usize, &words, last as usize)
    }

    /// Checks a sequence of markers and literals, which may not be in the canonical
    /// form, and returns a canonical bitmap.
    pub(crate) fn from_words(bit_len: usize, words: &[W], last: usize) -> io::Result<Self> {
        let expected = bit_len.div_ceil(W::BITS) as u64;
        let mut bitmap = Self::with_capacity(words.len() + 1);
        let mut total = 0;
        let mut last_marker = 0;
        let mut position = 0;
        while position < words.len() {
            let marker = Marker::decode(words[position]);
            let end = position + 1 + marker.literals;
            let Some(literals) = words.get(position + 1..end) else {
                return Err(invalid("there are missing literal words"));
            };
            total += marker.run + marker.literals as u64;
            if total > expected {
                break;
            }
            bitmap.push_run(marker.bit, marker.run);
            for &word in literals {
                bitmap.push_word(word);
            }
            last_marker = position;
            position = end;
        }
        if total != expected {
            return Err(invalid("the number of words does not match the length"));
        }
        if last != last_marker {
            return Err(invalid("the position of the last marker is wrong"));
        }
        bitmap.finish(bit_len);
        Ok(bitmap)
    }
}

fn read_u32(reader: &mut impl Read) -> io::Result<u32> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    Ok(u32::from_be_bytes(bytes))
}

fn invalid(message: &str) -> Error {
    Error::new(ErrorKind::InvalidData, format!("invalid bitmap: {message}"))
}
