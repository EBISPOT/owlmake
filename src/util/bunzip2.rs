//! Reading a bzip2 file: the document each of its streams holds, one after the
//! other.
//!
//! A stream is a header (`BZh`, and the block size in hundreds of kilobytes),
//! blocks, and a trailer. A block is the Burrows-Wheeler transform of up to that
//! many bytes, itself run through a move-to-front list, run lengths and up to
//! six Huffman tables that take turns every fifty symbols.
//!
//! One block is held at a time, so a file of any size is read in the same memory.

use std::io::{BufRead, Write};

use anyhow::{bail, Context, Result};

/// The bits of a stream, most significant first.
struct Bits<R> {
    file: R,
    /// The byte the next bit is in, and how many of its bits are left.
    byte: u8,
    left: usize,
}

impl<R: BufRead> Bits<R> {
    fn take(&mut self, n: usize) -> Result<u32> {
        let (mut out, mut wanted) = (0, n);
        while wanted > 0 {
            if self.left == 0 {
                self.byte = self.next_byte()?.context("it stops part-way")?;
                self.left = 8;
            }
            let some = wanted.min(self.left);
            self.left -= some;
            out = out << some | u32::from(self.byte >> self.left) & ((1 << some) - 1);
            wanted -= some;
        }
        Ok(out)
    }

    fn bit(&mut self) -> Result<bool> {
        Ok(self.take(1)? == 1)
    }

    fn next_byte(&mut self) -> std::io::Result<Option<u8>> {
        let byte = self.file.fill_buf()?.first().copied();
        self.file.consume(byte.map_or(0, |_| 1));
        Ok(byte)
    }

    /// Whether a stream starts at the next whole byte, which is read up to its block size.
    fn at_a_stream(&mut self) -> Result<bool> {
        self.left = 0;
        for byte in b"BZh" {
            if self.next_byte()? != Some(*byte) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// A Huffman table, as the lengths of its symbols' codes give it: the codes of
/// one length follow each other in the order of their symbols.
struct Table {
    /// For each length, the first code of it, how many there are, and where
    /// their symbols start in `symbols`.
    lengths: [(u32, u32, usize); 21],
    symbols: Vec<u16>,
}

impl Table {
    fn of(lengths: &[u8]) -> Table {
        let mut table = Table { lengths: [(0, 0, 0); 21], symbols: Vec::with_capacity(lengths.len()) };
        let mut code = 0u32;
        for length in 1..=20u8 {
            let start = table.symbols.len();
            table.symbols.extend((0..lengths.len()).filter(|s| lengths[*s] == length).map(|s| s as u16));
            let count = (table.symbols.len() - start) as u32;
            table.lengths[usize::from(length)] = (code, count, start);
            code = (code + count) << 1;
        }
        table
    }

    fn read(&self, bits: &mut Bits<impl BufRead>) -> Result<u16> {
        let mut code = 0u32;
        for (first, count, start) in &self.lengths[1..] {
            code = code << 1 | bits.take(1)?;
            if code >= *first && code - first < *count {
                return Ok(self.symbols[start + (code - first) as usize]);
            }
        }
        bail!("it holds a code no table has")
    }
}

/// What a block holds on its way to `to`, with the checksum of what has passed: CRC-32
/// with its bits most significant first.
struct Passed<'a, W> {
    to: &'a mut W,
    some: Vec<u8>,
    checksum: u32,
}

impl<W: Write> Passed<'_, W> {
    const AT_A_TIME: usize = 1 << 16;

    /// What each value of the byte that leaves a checksum adds to the rest of it.
    const LEAVING: [u32; 256] = {
        let mut table = [0; 256];
        let mut value = 0;
        while value < 256 {
            let mut crc = (value as u32) << 24;
            let mut bit = 0;
            while bit < 8 {
                crc = if crc & 1 << 31 != 0 { crc << 1 ^ 0x04c1_1db7 } else { crc << 1 };
                bit += 1;
            }
            table[value] = crc;
            value += 1;
        }
        table
    };

    fn put(&mut self, byte: u8, times: usize) -> Result<()> {
        self.some.extend(std::iter::repeat_n(byte, times));
        if self.some.len() >= Self::AT_A_TIME { self.write() } else { Ok(()) }
    }

    fn write(&mut self) -> Result<()> {
        for byte in &self.some {
            self.checksum = self.checksum << 8 ^ Self::LEAVING[usize::from((self.checksum >> 24) as u8 ^ byte)];
        }
        self.to.write_all(&self.some).context("holding what is in it")?;
        self.some.clear();
        Ok(())
    }
}

/// Write the document `file` holds as a bzip2 file to `out`. Where it fails, what `out` was
/// given is a part of a document, or none.
pub(crate) fn bunzip2(file: impl BufRead, out: &mut impl Write) -> Result<()> {
    let mut bits = Bits { file, byte: 0, left: 0 };
    let mut streams = 0;
    // What follows a stream and is no other is passed over.
    while bits.at_a_stream()? {
        let size = match bits.take(8)? {
            digit @ 0x31..=0x39 => (digit - 0x30) as usize * 100_000,
            _ => bail!("its block size is none there is"),
        };
        let mut all = 0u32;
        loop {
            let marker = u64::from(bits.take(24)?) << 24 | u64::from(bits.take(24)?);
            let crc = bits.take(32)?;
            match marker {
                0x3141_5926_5359 => {
                    let mut passed = Passed { to: &mut *out, some: Vec::new(), checksum: !0 };
                    block(&mut bits, size, &mut passed)?;
                    passed.write()?;
                    if !passed.checksum != crc {
                        bail!("a block of it does not have the checksum it says");
                    }
                    all = all.rotate_left(1) ^ crc;
                }
                0x1772_4538_5090 if all == crc => break,
                0x1772_4538_5090 => bail!("it does not have the checksum it says"),
                _ => bail!("a block of it starts with no marker"),
            }
        }
        streams += 1;
    }
    if streams == 0 {
        bail!("it is not a bzip2 file");
    }
    Ok(())
}

/// Read one block, of at most `size` bytes before its run lengths are undone,
/// into `out`.
fn block(bits: &mut Bits<impl BufRead>, size: usize, out: &mut Passed<impl Write>) -> Result<()> {
    if bits.bit()? {
        bail!("it is of the randomised kind, which bzip2 no longer writes");
    }
    let origin = bits.take(24)? as usize;
    // The bytes the block has, sixteen at a time.
    let ranges = bits.take(16)?;
    let mut front: Vec<u8> = Vec::new();
    for range in (0..16u32).filter(|r| ranges & 0x8000 >> r != 0) {
        let used = bits.take(16)?;
        front.extend((0..16u32).filter(|b| used & 0x8000 >> b != 0).map(|b| (range * 16 + b) as u8));
    }
    let end = front.len() as u16 + 1;
    let tables = bits.take(3)? as usize;
    if front.is_empty() || !(2..=6).contains(&tables) {
        bail!("a block of it has no bytes or no tables");
    }
    // Which table each fifty symbols are read by, as places in a list whose
    // last named comes to the front.
    let mut order: Vec<usize> = (0..tables).collect();
    let mut turns = Vec::new();
    for _ in 0..bits.take(15)? {
        let mut place = 0;
        while bits.bit()? {
            place += 1;
        }
        if place >= tables {
            bail!("a block of it names a table it does not have");
        }
        order[..=place].rotate_right(1);
        turns.push(order[0]);
    }
    // The length of each symbol's code, as steps from the length before it.
    let mut read_by = Vec::with_capacity(tables);
    for _ in 0..tables {
        let mut length = bits.take(5)? as i32;
        let mut lengths = Vec::with_capacity(usize::from(end) + 1);
        for _ in 0..=end {
            while bits.bit()? {
                length += if bits.bit()? { -1 } else { 1 };
            }
            if !(1..=20).contains(&length) {
                bail!("a table of it has a code of no length");
            }
            lengths.push(length as u8);
        }
        read_by.push(Table::of(&lengths));
    }

    // The transform, each entry with its byte in the low eight bits.
    let mut entries: Vec<u32> = Vec::new();
    let (mut run, mut place) = (0usize, 1usize);
    let mut read = 0usize;
    loop {
        let table = turns.get(read / 50).context("a block of it has more symbols than tables for them")?;
        let symbol = read_by[*table].read(bits)?;
        read += 1;
        if symbol <= 1 {
            // A digit of a run length, 1 or 2, least significant first.
            run += place << symbol;
            place = (place << 1).min(1 << 24);
        } else {
            entries.extend(std::iter::repeat_n(u32::from(front[0]), run.min(size + 1)));
            (run, place) = (0, 1);
            if symbol != end {
                front[..usize::from(symbol)].rotate_right(1);
                entries.push(u32::from(front[0]));
            }
        }
        if entries.len() > size || run > size {
            bail!("a block of it is longer than it says");
        }
        if symbol == end {
            break;
        }
    }
    if origin >= entries.len() {
        bail!("a block of it starts outside itself");
    }

    // Undo the transform: the entry that follows each is kept above its byte.
    let mut starts = [0u32; 257];
    for entry in &entries {
        starts[*entry as usize + 1] += 1;
    }
    for i in 1..257 {
        starts[i] += starts[i - 1];
    }
    for i in 0..entries.len() {
        let byte = (entries[i] & 0xff) as usize;
        entries[starts[byte] as usize] |= (i as u32) << 8;
        starts[byte] += 1;
    }
    // Four of one byte are followed by how many more of it there are.
    let mut at = entries[origin] >> 8;
    let (mut last, mut same) = (None, 0);
    for _ in 0..entries.len() {
        let entry = entries[at as usize];
        at = entry >> 8;
        let byte = (entry & 0xff) as u8;
        if same == 4 {
            out.put(last.unwrap_or_default(), usize::from(byte))?;
            (last, same) = (None, 0);
            continue;
        }
        same = if last == Some(byte) { same + 1 } else { 1 };
        last = Some(byte);
        out.put(byte, 1)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Result;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    /// The document of `file`, read `at_a_time` bytes at a time.
    fn read(file: &[u8], at_a_time: usize) -> Result<Vec<u8>> {
        let mut document = Vec::new();
        super::bunzip2(std::io::BufReader::with_capacity(at_a_time, file), &mut document)?;
        Ok(document)
    }

    /// `hello world` fifty times, as bzip2 1.0.8 writes it, and an empty file.
    const HELLO: &str = "425a6839314159265359895aec8c00007cd180001040000644908020004052a86688419311ea2c4588b11691711711688ba8b117517e2ee48a70a12112b5d918";
    const EMPTY: &str = "425a683917724538509000000000";

    #[test]
    fn a_bzip2_file_is_read() {
        let hello = "hello world\n".repeat(50).into_bytes();
        // One stream after another, and what is none after them.
        let twice = [bytes(HELLO), bytes(EMPTY), bytes(HELLO), b"BZend".to_vec()].concat();
        for at_a_time in 1..=twice.len() + 1 {
            assert_eq!(read(&bytes(HELLO), at_a_time).unwrap(), hello);
            assert_eq!(read(&bytes(EMPTY), at_a_time).unwrap(), b"");
            assert_eq!(read(&twice, at_a_time).unwrap(), hello.repeat(2));
        }
    }

    #[test]
    fn a_file_that_is_none_or_is_damaged_is_refused() {
        let hello = bytes(HELLO);
        let mut damaged = hello.clone();
        damaged[40] ^= 0x10;
        for (what, file, said) in [
            ("not one", b"<html>".to_vec(), "not a bzip2 file"),
            ("empty", vec![], "not a bzip2 file"),
            ("cut short", hello[..30].to_vec(), "stops part-way"),
            ("damaged", damaged, "checksum"),
        ] {
            let why = read(&file, 7).expect_err(what).to_string();
            assert!(why.contains(said), "{what}: {why}");
        }
    }
}
