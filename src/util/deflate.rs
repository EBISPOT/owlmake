//! Data deflated (RFC 1951) into the bytes `gzip` writes at each level.
//!
//! A deflated stream says how to put data together, and there are many ways to say it:
//! which earlier bytes a run is copied from, where a block ends, and which of three codes a
//! block is in. So the bytes are decided here by each of these choices, and they are the
//! ones of Jean-loup Gailly's deflate, which zlib (zlib licence) has as well. Where the two
//! differ it is as gzip has it: 32,768 symbols to a block, a block that ends early where its
//! text has become easier to pack, and a matcher that looks past the end of the data.
//!
//! [`Matcher`] finds the runs, and [`Block`] writes a block of them.

const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;

/// How far back a run may be copied from is a little less than this.
const WINDOW: usize = 1 << 15;
/// The bytes that are to be there ahead of the place that is matched.
const MIN_LOOKAHEAD: usize = MAX_MATCH + MIN_MATCH + 1;
const MAX_DISTANCE: usize = WINDOW - MIN_LOOKAHEAD;
/// A run of three bytes is worth its code only this near.
const TOO_FAR: usize = 4096;

const HASH: usize = 1 << 15;
const HASH_SHIFT: u32 = 5;
/// No place in the window. The first of its places is one too: nothing is matched there.
const NONE: usize = 0;

/// How hard a level looks for a run.
struct Effort {
    /// The run in hand past which a quarter of the places are tried.
    good: usize,
    /// At level 4 and above, the run in hand past which none is looked for. Below, the
    /// longest run whose every place is entered in the hash.
    lazy: usize,
    /// The run past which no longer one is looked for.
    nice: usize,
    /// The places that are tried.
    chain: usize,
}

const EFFORTS: [Effort; 9] = [
    Effort { good: 4, lazy: 4, nice: 8, chain: 4 },
    Effort { good: 4, lazy: 5, nice: 16, chain: 8 },
    Effort { good: 4, lazy: 6, nice: 32, chain: 32 },
    Effort { good: 4, lazy: 4, nice: 16, chain: 16 },
    Effort { good: 8, lazy: 16, nice: 32, chain: 32 },
    Effort { good: 8, lazy: 16, nice: 128, chain: 128 },
    Effort { good: 8, lazy: 32, nice: 128, chain: 256 },
    Effort { good: 32, lazy: 128, nice: 258, chain: 1024 },
    Effort { good: 32, lazy: 258, nice: 258, chain: 4096 },
];

/// Add `data`, deflated at `level`, from 1 to 9, to `out`.
pub(super) fn deflate(data: &[u8], level: u32, out: &mut Vec<u8>) {
    let mut matcher = Matcher::new(data, level, std::mem::take(out));
    match level {
        1..=3 => matcher.at_once(),
        _ => matcher.lazily(),
    }
    matcher.block.bits.align();
    *out = matcher.block.bits.out;
}

/// The data as it goes through a window of twice [`WINDOW`], and the places in it by the
/// three bytes that stand there.
struct Matcher<'a> {
    /// What of the data has not come into the window.
    rest: &'a [u8],
    /// Nothing more comes.
    ended: bool,
    window: Vec<u8>,
    /// The last place of each hash, and for each place the one before it of its hash.
    head: Vec<u16>,
    prev: Vec<u16>,
    hash: usize,
    effort: &'static Effort,
    /// The place that is matched, and how many bytes stand from it on.
    at: usize,
    ahead: usize,
    /// Where the block began, which may be a place the window has left.
    began: isize,
    /// Where the last run was found.
    found: usize,
    block: Block,
}

impl<'a> Matcher<'a> {
    fn new(data: &'a [u8], level: u32, out: Vec<u8>) -> Matcher<'a> {
        let mut matcher = Matcher {
            rest: data,
            ended: false,
            window: vec![0; 2 * WINDOW],
            head: vec![0; HASH],
            prev: vec![0; WINDOW],
            hash: 0,
            effort: &EFFORTS[level as usize - 1],
            at: 0,
            ahead: 0,
            began: 0,
            found: 0,
            block: Block::new(level, out),
        };
        matcher.fill();
        matcher.roll(matcher.window[0]);
        matcher.roll(matcher.window[1]);
        matcher
    }

    /// Bring the hash on by a byte.
    fn roll(&mut self, byte: u8) {
        self.hash = ((self.hash << HASH_SHIFT) ^ byte as usize) & (HASH - 1);
    }

    /// Enter the place `at`, and give the last one of its hash.
    fn enter(&mut self) -> usize {
        self.roll(self.window[self.at + MIN_MATCH - 1]);
        let last = self.head[self.hash];
        self.prev[self.at % WINDOW] = last;
        self.head[self.hash] = self.at as u16;
        last as usize
    }

    /// Take more of the data in, wherever a run may need more than there is.
    fn fill(&mut self) {
        while self.ahead < MIN_LOOKAHEAD && !self.ended {
            if self.at >= WINDOW + MAX_DISTANCE {
                self.window.copy_within(WINDOW.., 0);
                self.at -= WINDOW;
                self.found = self.found.wrapping_sub(WINDOW);
                self.began -= WINDOW as isize;
                for place in self.head.iter_mut().chain(&mut self.prev) {
                    *place = place.saturating_sub(WINDOW as u16);
                }
            }
            let end = self.at + self.ahead;
            let taken = self.rest.len().min(self.window.len() - end);
            if taken == 0 {
                self.ended = true;
                self.window.iter_mut().skip(end).take(MIN_MATCH - 1).for_each(|byte| *byte = 0);
            }
            let (come, rest) = self.rest.split_at(taken);
            self.window[end..end + taken].copy_from_slice(come);
            self.rest = rest;
            self.ahead += taken;
        }
    }

    /// The longest run at `at` longer than `best`, tried from `place` back, or `best`. Where
    /// it is found is `found`. It may be longer than what is ahead.
    fn longest(&mut self, mut place: usize, mut best: usize) -> usize {
        let limit = self.at.saturating_sub(MAX_DISTANCE);
        let mut tries = if best >= self.effort.good { self.effort.chain >> 2 } else { self.effort.chain };
        let scan = &self.window[self.at..self.at + MAX_MATCH];
        loop {
            let run = &self.window[place..place + MAX_MATCH];
            if run[best] == scan[best] && run[best - 1] == scan[best - 1] && run[..2] == scan[..2] {
                // One hash and two bytes alike make the third so.
                let alike = MIN_MATCH + run[MIN_MATCH..].iter().zip(&scan[MIN_MATCH..]).take_while(|(a, b)| a == b).count();
                if alike > best {
                    self.found = place;
                    best = alike;
                    if best >= self.effort.nice || best == MAX_MATCH {
                        return best;
                    }
                }
            }
            place = self.prev[place % WINDOW] as usize;
            tries -= 1;
            if place <= limit || tries == 0 {
                return best;
            }
        }
    }

    /// Whether a run may be looked for at `place`.
    fn is_near(&self, place: usize) -> bool {
        place != NONE && self.at - place <= MAX_DISTANCE && self.at <= self.window.len() - MIN_LOOKAHEAD
    }

    /// End the block here.
    fn flush(&mut self, last: bool) {
        let length = (self.at as isize - self.began) as usize;
        let text = usize::try_from(self.began).ok().map(|began| &self.window[began..self.at]);
        self.block.write(text, length, last);
        self.began = self.at as isize;
    }

    fn literal(&mut self, byte: u8) -> bool {
        let length = (self.at as isize - self.began) as usize;
        self.block.literal(byte, length)
    }

    fn run(&mut self, length: usize, distance: usize) -> bool {
        let text = (self.at as isize - self.began) as usize;
        self.block.run(length, distance, text)
    }

    /// Take each run where it is found.
    fn at_once(&mut self) {
        while self.ahead != 0 {
            let place = self.enter();
            let length = match self.is_near(place) {
                true => self.longest(place, MIN_MATCH - 1).min(self.ahead),
                false => 0,
            };
            let full;
            if length >= MIN_MATCH {
                full = self.run(length, self.at - self.found);
                self.ahead -= length;
                if length <= self.effort.lazy {
                    for _ in 1..length {
                        self.at += 1;
                        self.enter();
                    }
                    self.at += 1;
                } else {
                    self.at += length;
                    self.hash = self.window[self.at] as usize;
                    self.roll(self.window[self.at + 1]);
                }
            } else {
                full = self.literal(self.window[self.at]);
                self.ahead -= 1;
                self.at += 1;
            }
            if full {
                self.flush(false);
            }
            self.fill();
        }
        self.flush(true);
    }

    /// Take a run only where the next place has no longer one.
    fn lazily(&mut self) {
        let mut length = MIN_MATCH - 1;
        // The byte before is not written, since a run may start here.
        let mut held = false;
        while self.ahead != 0 {
            let place = self.enter();
            let (before, found) = (length, self.found);
            length = MIN_MATCH - 1;
            if self.is_near(place) && before < self.effort.lazy {
                length = self.longest(place, before).min(self.ahead);
                if length == MIN_MATCH && self.at - self.found > TOO_FAR {
                    length -= 1;
                }
            }
            if before >= MIN_MATCH && length <= before {
                let full = self.run(before, self.at - 1 - found);
                self.ahead -= before - 1;
                for _ in 2..before {
                    self.at += 1;
                    self.enter();
                }
                self.at += 1;
                held = false;
                length = MIN_MATCH - 1;
                if full {
                    self.flush(false);
                }
            } else {
                if held && self.literal(self.window[self.at - 1]) {
                    self.flush(false);
                }
                held = true;
                self.at += 1;
                self.ahead -= 1;
            }
            self.fill();
        }
        if held {
            self.literal(self.window[self.at - 1]);
        }
        self.flush(true);
    }
}

const LENGTH_CODES: usize = 29;
const LITERALS: usize = 256;
const END_OF_BLOCK: usize = 256;
/// The literals, the end of the block, and the lengths.
const TEXT_CODES: usize = LITERALS + 1 + LENGTH_CODES;
const DISTANCE_CODES: usize = 30;
/// The lengths of codes, and three ways to repeat one.
const CODE_CODES: usize = 19;

const REPEAT_LAST: usize = 16;
const REPEAT_ZERO: usize = 17;
const REPEAT_ZERO_LONG: usize = 18;

const MAX_BITS: usize = 15;
const MAX_CODE_BITS: usize = 7;

/// The bits that follow the code of a length, of a distance, and of a repetition.
const LENGTH_BITS: [u8; LENGTH_CODES] =
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DISTANCE_BITS: [u8; DISTANCE_CODES] =
    [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const REPEAT_BITS: [u8; CODE_CODES] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 7];

/// The order the lengths of the third code are written in, the likeliest first.
const CODE_ORDER: [usize; CODE_CODES] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// The symbols a block has.
const SYMBOLS: usize = 1 << 15;

/// The first length, and the first distance, less the least, of each code.
fn bases<const N: usize>(bits: [u8; N]) -> [usize; N] {
    let mut next = 0;
    bits.map(|bits| {
        next += 1 << bits;
        next - (1 << bits)
    })
}

/// A symbol of a code: how often it is written, then its bits and how many they are.
#[derive(Clone, Copy, Default)]
struct Symbol {
    count: u32,
    code: u16,
    bits: u8,
}

/// The bits of a stream, the lowest of a byte first.
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: usize, bits: u8) {
        self.held |= (value as u64) << self.count;
        self.count += bits as u32;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    fn symbol(&mut self, symbol: &Symbol) {
        self.put(symbol.code as usize, symbol.bits);
    }

    /// Go on to the next whole byte.
    fn align(&mut self) {
        self.put(0, (8 - self.count as u8) % 8);
    }
}

/// The symbols of a block, and the codes they are written in.
struct Block {
    level: u32,
    /// A length less the least with its distance, or a byte with none.
    symbols: Vec<(u8, u16)>,
    runs: usize,
    text: [Symbol; TEXT_CODES],
    distances: [Symbol; DISTANCE_CODES],
    fixed_text: [Symbol; TEXT_CODES + 2],
    fixed_distances: [Symbol; DISTANCE_CODES],
    length_bases: [usize; LENGTH_CODES],
    distance_bases: [usize; DISTANCE_CODES],
    /// The code of a length less the least.
    length_codes: [u8; 256],
    bits: Bits,
}

impl Block {
    fn new(level: u32, out: Vec<u8>) -> Block {
        let (length_bases, distance_bases) = (bases(LENGTH_BITS), bases(DISTANCE_BITS));
        let mut length_codes = [0; 256];
        for (length, code) in length_codes.iter_mut().enumerate() {
            *code = length_bases.partition_point(|base| *base <= length) as u8 - 1;
        }
        // The longest run has a code of its own, though the one before it reaches it too.
        length_codes[MAX_MATCH - MIN_MATCH] = LENGTH_CODES as u8 - 1;
        let mut fixed_text = [Symbol::default(); TEXT_CODES + 2];
        for (symbol, of) in fixed_text.iter_mut().enumerate() {
            of.bits = match symbol {
                0..=143 | 280.. => 8,
                144..=255 => 9,
                _ => 7,
            };
        }
        assign(&mut fixed_text);
        let mut fixed_distances = [Symbol { bits: 5, ..Symbol::default() }; DISTANCE_CODES];
        assign(&mut fixed_distances);
        let mut block = Block {
            level,
            symbols: Vec::with_capacity(SYMBOLS),
            runs: 0,
            text: [Symbol::default(); TEXT_CODES],
            distances: [Symbol::default(); DISTANCE_CODES],
            fixed_text,
            fixed_distances,
            length_bases,
            distance_bases,
            length_codes,
            bits: Bits { out, held: 0, count: 0 },
        };
        block.clear();
        block
    }

    fn clear(&mut self) {
        self.symbols.clear();
        self.runs = 0;
        self.text = [Symbol::default(); TEXT_CODES];
        self.distances = [Symbol::default(); DISTANCE_CODES];
        self.text[END_OF_BLOCK].count = 1;
    }

    /// The code of a distance less the least.
    fn distance_code(&self, distance: usize) -> usize {
        self.distance_bases.partition_point(|base| *base <= distance) - 1
    }

    /// Add a byte, or a run. Each says whether the block is to end, `text` being the bytes it
    /// stands for up to the place that is matched.
    fn literal(&mut self, byte: u8, text: usize) -> bool {
        self.symbols.push((byte, 0));
        self.text[byte as usize].count += 1;
        self.is_full(text)
    }

    fn run(&mut self, length: usize, distance: usize, text: usize) -> bool {
        let length = (length - MIN_MATCH) as u8;
        self.symbols.push((length, distance as u16));
        self.runs += 1;
        self.text[LITERALS + 1 + self.length_codes[length as usize] as usize].count += 1;
        self.distances[self.distance_code(distance - 1)].count += 1;
        self.is_full(text)
    }

    /// The symbols are all there are to be, or they pack the text well enough, with few runs
    /// among them, that codes of its own are to be made for what follows.
    fn is_full(&self, text: usize) -> bool {
        let symbols = self.symbols.len();
        if self.level > 2 && symbols % 4096 == 0 {
            let of_distances = self.distances.iter().zip(DISTANCE_BITS).map(|(of, bits)| of.count as usize * (5 + bits as usize));
            let packed = (symbols * 8 + of_distances.sum::<usize>()) / 8;
            if self.runs < symbols / 2 && packed < text / 2 {
                return true;
            }
        }
        symbols == SYMBOLS - 1
    }

    /// Write the block: its `length` bytes as they are where they are in the window as `text`
    /// and no code is shorter, else in the fixed codes where codes of its own are no shorter.
    fn write(&mut self, text: Option<&[u8]>, length: usize, last: bool) {
        let (mut own, mut fixed) = (0, 0);
        let last_text = build(&mut self.text, &LENGTH_BITS_OF_TEXT, MAX_BITS, Some(&self.fixed_text), &mut own, &mut fixed);
        let last_distance = build(&mut self.distances, &DISTANCE_BITS, MAX_BITS, Some(&self.fixed_distances), &mut own, &mut fixed);
        let mut codes = [Symbol::default(); CODE_CODES];
        repetitions(&self.text[..=last_text], |code, _| codes[code].count += 1);
        repetitions(&self.distances[..=last_distance], |code, _| codes[code].count += 1);
        build(&mut codes, &REPEAT_BITS, MAX_CODE_BITS, None, &mut own, &mut fixed);
        let last_code = (3..CODE_CODES).rev().find(|i| codes[CODE_ORDER[*i]].bits != 0).unwrap_or(2);
        own += 3 * (last_code + 1) + 5 + 5 + 4;

        // In bytes, with the three bits that open a block.
        let (own, fixed) = ((own + 3 + 7) / 8, (fixed + 3 + 7) / 8);
        let shortest = own.min(fixed);
        let opens = |kind: usize| (kind << 1) + last as usize;
        match text {
            Some(text) if length + 4 <= shortest => {
                self.bits.put(opens(0), 3);
                self.bits.align();
                self.bits.put(length & 0xffff, 16);
                self.bits.put(!length & 0xffff, 16);
                self.bits.out.extend_from_slice(text);
            }
            _ if fixed == shortest => {
                self.bits.put(opens(1), 3);
                let (text, distances) = (self.fixed_text, self.fixed_distances);
                self.put_symbols(&text, &distances);
            }
            _ => {
                self.bits.put(opens(2), 3);
                self.bits.put(last_text + 1 - 257, 5);
                self.bits.put(last_distance + 1 - 1, 5);
                self.bits.put(last_code + 1 - 4, 4);
                for code in &CODE_ORDER[..=last_code] {
                    self.bits.put(codes[*code].bits as usize, 3);
                }
                let (text, distances) = (self.text, self.distances);
                for lengths in [&text[..=last_text], &distances[..=last_distance]] {
                    repetitions(lengths, |code, times| {
                        self.bits.symbol(&codes[code]);
                        self.bits.put(times, REPEAT_BITS[code]);
                    });
                }
                self.put_symbols(&text, &distances);
            }
        }
        self.clear();
    }

    fn put_symbols(&mut self, text: &[Symbol], distances: &[Symbol]) {
        for (byte, distance) in std::mem::take(&mut self.symbols) {
            if distance == 0 {
                self.bits.symbol(&text[byte as usize]);
                continue;
            }
            let code = self.length_codes[byte as usize] as usize;
            self.bits.symbol(&text[LITERALS + 1 + code]);
            self.bits.put((byte as usize).saturating_sub(self.length_bases[code]), LENGTH_BITS[code]);
            let distance = distance as usize - 1;
            let code = self.distance_code(distance);
            self.bits.symbol(&distances[code]);
            self.bits.put(distance - self.distance_bases[code], DISTANCE_BITS[code]);
        }
        self.bits.symbol(&text[END_OF_BLOCK]);
    }
}

/// The bits that follow each symbol of the text's code.
const LENGTH_BITS_OF_TEXT: [u8; TEXT_CODES] = {
    let mut bits = [0; TEXT_CODES];
    let mut code = 0;
    while code < LENGTH_CODES {
        bits[LITERALS + 1 + code] = LENGTH_BITS[code];
        code += 1;
    }
    bits
};

/// Go through the lengths of a code as they are written: each as itself with nothing beside
/// it, or as a repetition with how many times it is beyond the least.
fn repetitions(symbols: &[Symbol], mut put: impl FnMut(usize, usize)) {
    let mut last = None;
    for run in symbols.chunk_by(|a, b| a.bits == b.bits) {
        let bits = run[0].bits as usize;
        let mut left = run.len();
        while left > 0 {
            // One that has not just been written is written before it is repeated.
            let again = bits == 0 || last == Some(bits);
            let most = if bits == 0 { 138 } else if again { 6 } else { 7 };
            let taken = left.min(most);
            left -= taken;
            match (bits, taken) {
                (0, 11..) => put(REPEAT_ZERO_LONG, taken - 11),
                (0, 3..) => put(REPEAT_ZERO, taken - 3),
                (_, 4..) if !again => {
                    put(bits, 0);
                    put(REPEAT_LAST, taken - 4);
                }
                (1.., 3..) if again => put(REPEAT_LAST, taken - 3),
                _ => (0..taken).for_each(|_| put(bits, 0)),
            }
            last = Some(bits);
        }
    }
}

/// Make the code of `symbols` by how often each is written, of no more than `most` bits, and
/// give the last symbol that has one. What the block has in it, with the bits `extra` that
/// follow each symbol, is added to `own`, and to `fixed` what it has in the fixed code.
fn build<const N: usize>(
    symbols: &mut [Symbol; N],
    extra: &[u8; N],
    most: usize,
    fixed_code: Option<&[Symbol]>,
    own: &mut usize,
    fixed: &mut usize,
) -> usize {
    // The tree: the symbols, then the nodes that join two.
    let mut counts: Vec<u32> = symbols.iter().map(|symbol| symbol.count).collect();
    let mut depths = vec![0u8; N];
    let mut parents = vec![0usize; 2 * N + 1];
    let mut heap: Vec<usize> = (0..N).filter(|symbol| counts[*symbol] != 0).collect();
    // A code has two symbols at least, so that each has a bit.
    let mut last = heap.last().copied();
    while heap.len() < 2 {
        let symbol = match last {
            Some(last_one) if last_one >= 2 => 0,
            _ => last.map_or(0, |symbol| symbol + 1),
        };
        if last.is_none_or(|of| of < 2) {
            last = Some(symbol);
        }
        counts[symbol] = 1;
        heap.push(symbol);
        // It is written nowhere.
        *own = own.wrapping_sub(1);
        if let Some(code) = fixed_code {
            *fixed = fixed.wrapping_sub(code[symbol].bits as usize);
        }
    }
    let last = last.unwrap_or_default();
    let mut heap = Heap { nodes: heap };
    (0..heap.nodes.len() / 2).rev().for_each(|at| heap.sink(at, &counts, &depths));
    // The nodes, each after those under it.
    let mut nodes = Vec::with_capacity(2 * N);
    while heap.nodes.len() >= 2 {
        let first = heap.nodes[0];
        let end = heap.nodes.pop().unwrap();
        heap.nodes[0] = end;
        heap.sink(0, &counts, &depths);
        let second = heap.nodes[0];
        nodes.extend([first, second]);
        let joined = counts.len();
        counts.push(counts[first] + counts[second]);
        depths.push(depths[first].max(depths[second]) + 1);
        parents[first] = joined;
        parents[second] = joined;
        heap.nodes[0] = joined;
        heap.sink(0, &counts, &depths);
    }
    let root = heap.nodes[0];

    // How many bits each node is from the root, no more than `most`, from the root down.
    let mut bits = vec![0u8; counts.len()];
    let mut of_length = [0usize; MAX_BITS + 1];
    let mut over = 0i32;
    for node in nodes.iter().rev().copied().filter(|node| *node != root) {
        let deep = bits[parents[node]] as usize + 1;
        bits[node] = deep.min(most) as u8;
        over += (deep > most) as i32;
        if node >= N {
            continue;
        }
        of_length[bits[node] as usize] += 1;
        let length = bits[node] as usize + extra[node] as usize;
        *own = own.wrapping_add(counts[node] as usize * length);
        if let Some(code) = fixed_code {
            *fixed = fixed.wrapping_add(counts[node] as usize * (code[node].bits as usize + extra[node] as usize));
        }
    }
    if over > 0 {
        // Move a leaf down beside each two that are too deep.
        while over > 0 {
            let above = (1..most).rev().find(|bits| of_length[*bits] != 0).unwrap();
            of_length[above] -= 1;
            of_length[above + 1] += 2;
            of_length[most] -= 1;
            over -= 2;
        }
        // The least of the symbols get the longest.
        let mut leaves = nodes.iter().copied().filter(|node| *node < N);
        for length in (1..=most).rev() {
            for leaf in leaves.by_ref().take(of_length[length]) {
                let change = (length as isize - bits[leaf] as isize) * counts[leaf] as isize;
                *own = own.wrapping_add_signed(change);
                bits[leaf] = length as u8;
            }
        }
    }
    for (symbol, bits) in symbols.iter_mut().zip(&bits) {
        symbol.bits = *bits;
    }
    assign(symbols);
    last
}

/// Nodes with the least at the front: the one that is written less, or as often and with
/// less under it.
struct Heap {
    nodes: Vec<usize>,
}

impl Heap {
    /// Move the node at `at` down to its place.
    fn sink(&mut self, mut at: usize, counts: &[u32], depths: &[u8]) {
        let node = self.nodes[at];
        let is_less = |a: usize, b: usize| (counts[a], depths[a]) <= (counts[b], depths[b]);
        loop {
            let mut under = 2 * at + 1;
            if under >= self.nodes.len() {
                break;
            }
            if under + 1 < self.nodes.len() && is_less(self.nodes[under + 1], self.nodes[under]) {
                under += 1;
            }
            if is_less(node, self.nodes[under]) {
                break;
            }
            self.nodes[at] = self.nodes[under];
            at = under;
        }
        self.nodes[at] = node;
    }
}

/// Give each symbol the code its number of bits makes: shorter ones first, in order, the
/// highest bit written first.
fn assign(symbols: &mut [Symbol]) {
    let mut next = 0u16;
    for bits in 1..=MAX_BITS as u8 {
        next <<= 1;
        for symbol in symbols.iter_mut().filter(|symbol| symbol.bits == bits) {
            symbol.code = next.reverse_bits() >> (16 - bits);
            next += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use sha1::{Digest, Sha1};
    use std::io::Read;

    /// Data of each kind, the bytes of `tests/fixtures/gzip`, is packed at every level into
    /// the bytes GNU gzip packs it into.
    #[test]
    fn data_is_packed_as_gzip_packs_it() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gzip");
        let answers = std::fs::read_to_string(folder.join("answers.tsv")).unwrap();
        let mut packed = 0;
        for answer in answers.lines().filter(|line| !line.starts_with('#')) {
            let [name, level, length, digest] = answer.split('\t').collect::<Vec<_>>()[..] else { panic!("{answer}") };
            let file = std::fs::File::open(folder.join(format!("{name}.gz"))).unwrap();
            let mut data = Vec::new();
            flate2::read::GzDecoder::new(file).read_to_end(&mut data).unwrap();
            let member = super::super::gzip::member(&data, 0, None, level.parse().unwrap());
            let found = (member.len().to_string(), format!("{:x}", Sha1::digest(&member)));
            assert_eq!(found, (length.to_string(), digest.to_string()), "{name} at level {level}");
            packed += 1;
        }
        assert_eq!(packed, 15 * 9);
    }
}
