//! QR codes for the phone page: bytes, error correction M, versions 1 to 10.

const EC_WORDS: [usize; 10] = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26];
const BLOCKS: [usize; 10] = [1, 1, 1, 2, 2, 4, 4, 4, 5, 5];
const WORDS: [usize; 10] = [26, 44, 70, 100, 134, 172, 196, 242, 292, 346];

struct Grid {
    size: usize,
    dark: Vec<bool>,
    /// Finder, timing, alignment and format: no data here
    fixed: Vec<bool>,
}

impl Grid {
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
        self.fixed[y * self.size + x] = true;
    }
    fn get(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }
}

fn times(a: u8, b: u8) -> u8 {
    let mut z = 0u8;
    for i in (0..8).rev() {
        z = (z << 1) ^ if z & 0x80 != 0 { 0x1D } else { 0 };
        z ^= if b >> i & 1 == 1 { a } else { 0 };
    }
    z
}

fn correction(data: &[u8], n: usize) -> Vec<u8> {
    let mut divisor = vec![0u8; n];
    divisor[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n {
            divisor[j] = times(divisor[j], root) ^ divisor.get(j + 1).copied().unwrap_or(0);
        }
        root = times(root, 2);
    }
    let mut rest = vec![0u8; n];
    for b in data {
        let factor = b ^ rest.remove(0);
        rest.push(0);
        rest.iter_mut().zip(&divisor).for_each(|(r, d)| *r ^= times(*d, factor));
    }
    rest
}

fn words(text: &[u8], version: usize) -> Vec<u8> {
    let (ec, blocks, all) = (EC_WORDS[version - 1], BLOCKS[version - 1], WORDS[version - 1]);
    let room = all - ec * blocks;
    let mut bits: Vec<bool> = vec![];
    let mut push = |value: usize, n: usize| (0..n).rev().for_each(|i| bits.push(value >> i & 1 == 1));
    push(4, 4);
    push(text.len(), if version < 10 { 8 } else { 16 });
    text.iter().for_each(|b| push(usize::from(*b), 8));
    push(0, 4);
    bits.truncate(room * 8);
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().enumerate().fold(0, |b, (i, on)| b | u8::from(*on) << (7 - i))).collect();
    let pads = [0xEC, 0x11].into_iter().cycle().take(room - data.len());
    data.extend(pads);
    // Short blocks first; the longer ones hold one more byte of data.
    let (short, long_ones) = (room / blocks, room % blocks);
    let mut parts = vec![];
    let mut rest = &data[..];
    for b in 0..blocks {
        let (part, after) = rest.split_at(short + usize::from(b >= blocks - long_ones));
        parts.push((part, correction(part, ec)));
        rest = after;
    }
    let mut out: Vec<u8> = (0..=short).flat_map(|i| parts.iter().filter_map(move |p| p.0.get(i).copied()).collect::<Vec<_>>()).collect();
    out.extend((0..ec).flat_map(|i| parts.iter().map(move |p| p.1[i]).collect::<Vec<_>>()));
    out
}

fn frame(version: usize) -> Grid {
    let size = version * 4 + 17;
    let mut g = Grid { size, dark: vec![false; size * size], fixed: vec![false; size * size] };
    for i in 0..size {
        g.set(6, i, i % 2 == 0);
        g.set(i, 6, i % 2 == 0);
    }
    for (cx, cy) in [(3i32, 3i32), (size as i32 - 4, 3), (3, size as i32 - 4)] {
        for (dy, dx) in (-4..=4).flat_map(|y| (-4..=4).map(move |x| (y, x))) {
            let (x, y) = (cx + dx, cy + dy);
            if (0..size as i32).contains(&x) && (0..size as i32).contains(&y) {
                let ring = i32::max(dx.abs(), dy.abs());
                g.set(x as usize, y as usize, ring != 2 && ring != 4);
            }
        }
    }
    if version > 1 {
        let n = version / 7 + 2;
        let step = (version * 4 + n * 2 + 1) / (n * 2 - 2) * 2;
        let mut places: Vec<usize> = (0..n - 1).map(|i| size - 7 - i * step).collect();
        places.push(6);
        for (i, &cy) in places.iter().enumerate() {
            for (j, &cx) in places.iter().enumerate() {
                let corner = (cx, cy) == (6, 6) || (cx, cy) == (size - 7, 6) || (cx, cy) == (6, size - 7);
                if !corner && (i < n && j < n) {
                    for (dy, dx) in (0..5usize).flat_map(|y| (0..5usize).map(move |x| (y, x))) {
                        g.set(cx + dx - 2, cy + dy - 2, usize::max(dx.abs_diff(2), dy.abs_diff(2)) != 1);
                    }
                }
            }
        }
    }
    if version >= 7 {
        let rest = (0..12).fold(version, |r, _| (r << 1) ^ ((r >> 11) * 0x1F25));
        let bits = version << 12 | rest;
        for i in 0..18 {
            let (a, b) = (size - 11 + i % 3, i / 3);
            g.set(a, b, bits >> i & 1 == 1);
            g.set(b, a, bits >> i & 1 == 1);
        }
    }
    format(&mut g, 0);
    g
}

fn format(g: &mut Grid, mask: usize) {
    let rest = (0..10).fold(mask, |r, _| (r << 1) ^ ((r >> 9) * 0x537));
    let bits = (mask << 10 | rest) ^ 0x5412;
    let on = |i: usize| bits >> i & 1 == 1;
    for i in 0..6 {
        g.set(8, i, on(i));
    }
    g.set(8, 7, on(6));
    g.set(8, 8, on(7));
    g.set(7, 8, on(8));
    for i in 9..15 {
        g.set(14 - i, 8, on(i));
    }
    let size = g.size;
    for i in 0..8 {
        g.set(size - 1 - i, 8, on(i));
    }
    for i in 8..15 {
        g.set(8, size - 15 + i, on(i));
    }
    g.set(8, size - 8, true);
}

fn masked(mask: usize, x: usize, y: usize) -> bool {
    0 == match mask {
        0 => (x + y) % 2,
        1 => y % 2,
        2 => x % 3,
        3 => (x + y) % 3,
        4 => (x / 3 + y / 2) % 2,
        5 => x * y % 2 + x * y % 3,
        6 => (x * y % 2 + x * y % 3) % 2,
        _ => ((x + y) % 2 + x * y % 3) % 2,
    }
}

/// How hard it is to read: long runs, blocks, and patterns that look like a corner.
fn trouble(g: &Grid) -> usize {
    let n = g.size;
    let mut sum = 0;
    for turned in [false, true] {
        for a in 0..n {
            let line: Vec<bool> = (0..n).map(|b| if turned { g.get(a, b) } else { g.get(b, a) }).collect();
            sum += line.chunk_by(|a, b| a == b).filter(|r| r.len() >= 5).map(|r| r.len() - 2).sum::<usize>();
            let corner = [true, false, true, true, true, false, true, false, false, false, false];
            sum += 40 * line.windows(11).filter(|w| **w == corner || w.iter().rev().eq(corner.iter())).count();
        }
    }
    for (y, x) in (0..n - 1).flat_map(|y| (0..n - 1).map(move |x| (y, x))) {
        let c = g.get(x, y);
        sum += 3 * usize::from(c == g.get(x + 1, y) && c == g.get(x, y + 1) && c == g.get(x + 1, y + 1));
    }
    let dark = g.dark.iter().filter(|d| **d).count();
    sum + (dark * 20).abs_diff(n * n * 10) / (n * n) * 10
}

fn code(text: &str) -> Option<Grid> {
    let version = (1..=10).find(|v| text.len() + if *v < 10 { 2 } else { 3 } <= WORDS[v - 1] - EC_WORDS[v - 1] * BLOCKS[v - 1])?;
    let data = words(text.as_bytes(), version);
    let best = (0..8).map(|mask| {
        let mut g = frame(version);
        let (size, mut bit) = (g.size, 0);
        let mut right = size - 1;
        loop {
            for step in 0..size {
                let up = (right + 1) & 2 == 0;
                let y = if up { size - 1 - step } else { step };
                for x in [right, right - 1] {
                    if !g.fixed[y * size + x] {
                        let on = data.get(bit / 8).is_some_and(|b| b >> (7 - bit % 8) & 1 == 1);
                        g.dark[y * size + x] = on ^ masked(mask, x, y);
                        bit += 1;
                    }
                }
            }
            match right {
                1 => break,
                8 => right = 5, // the column of the timing pattern
                _ => right -= 2,
            }
        }
        format(&mut g, mask);
        g
    });
    best.min_by_key(trouble)
}

/// A black and white picture with the quiet edge that a camera needs.
pub fn svg(text: &str) -> Option<String> {
    let g = code(text)?;
    let n = g.size + 8;
    let mut path = String::new();
    for (y, x) in (0..g.size).flat_map(|y| (0..g.size).map(move |x| (y, x))).filter(|(y, x)| g.get(*x, *y)) {
        path += &format!("M{} {}h1v1h-1z", x + 4, y + 4);
    }
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {n} {n}\" shape-rendering=\"crispEdges\"><path fill=\"#fff\" d=\"M0 0h{n}v{n}H0z\"/><path d=\"{path}\"/></svg>"
    ))
}
