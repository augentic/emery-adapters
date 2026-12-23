//! Templates each path segment holding a value the recordings show as the
//! user's own.
//!
//! The recorder templates ids and keeps every other segment as sent, so a
//! name the user signed in with stays in a path. A segment holds the user's
//! own value where the recordings show that value elsewhere:
//!
//! - typed into a field;
//! - as a control's name the recorder masked;
//! - in a response, where the segment is spelled like an identifier, with a
//!   letter and a digit.
//!
//! The recorder keeps such values as hashes alone, so a segment is hashed
//! the same way to compare. Such a segment reads `{value}`, like an id.

use std::fmt::Write as _;

use super::Read;
use super::recording::Recording;

const VALUE: &str = "{value}";

// The bounds of a value the recorder hashes, in characters.
const SHORTEST: usize = 3;
const LONGEST: usize = 200;

// Rewrites the paths, routes, and response shape keys of every recording
// with each segment holding the user's value templated.
pub fn template(reads: &mut [Read]) {
    let mut values = Values::default();
    for read in reads.iter() {
        values.gather(&read.recording);
    }
    if values.typed.is_empty() && values.named.is_empty() && values.held.is_empty() {
        return;
    }
    for read in reads.iter_mut() {
        values.apply(&mut read.recording);
    }
}

// The hashes of the values the recordings show as the user's own. A typed
// value and a response value are hashed as the recorder compares values,
// a masked name exactly.
#[derive(Default)]
struct Values {
    typed: Vec<String>,
    named: Vec<String>,
    held: Vec<String>,
}

impl Values {
    fn gather(&mut self, recording: &Recording) {
        self.held.extend(recording.held.iter().cloned());
        for step in recording.scenarios.iter().flat_map(|scenario| &scenario.steps) {
            let action = &step.action;
            self.typed.extend(action.value.as_ref().and_then(|value| value.hash.clone()));
            self.named.extend(action.target.as_ref().and_then(|target| target.name_hash.clone()));
            self.named.extend(step.controls.iter().filter_map(|control| control.name_hash.clone()));
        }
    }

    fn apply(&self, recording: &mut Recording) {
        for step in recording.scenarios.iter_mut().flat_map(|scenario| &mut scenario.steps) {
            if let Some(route) = &mut step.route {
                *route = self.path(route);
            }
            if let Some(path) = &mut step.action.path {
                *path = self.path(path);
            }
            for call in &mut step.calls {
                call.path = self.path(&call.path);
                if let Some(key) = &mut call.shape {
                    *key = self.key(key);
                }
            }
        }
        for shape in &mut recording.shapes {
            shape.path = self.path(&shape.path);
            shape.key = self.key(&shape.key);
        }
    }

    fn path(&self, path: &str) -> String {
        let segments = path.split('/');
        let templated = segments.map(|segment| if self.holds(segment) { VALUE } else { segment });
        templated.collect::<Vec<&str>>().join("/")
    }

    // A shape's key, `GET /api/items?page 200`, with its path templated.
    fn key(&self, key: &str) -> String {
        let Some((method, rest)) = key.split_once(' ') else { return key.to_owned() };
        let Some((target, status)) = rest.rsplit_once(' ') else { return key.to_owned() };
        let (path, query) =
            target.split_once('?').map_or((target, None), |(path, query)| (path, Some(query)));
        let mut templated = format!("{method} {}", self.path(path));
        if let Some(query) = query {
            let _ = write!(templated, "?{query}");
        }
        let _ = write!(templated, " {status}");
        templated
    }

    fn holds(&self, segment: &str) -> bool {
        if segment.starts_with('{') || version(segment) {
            return false;
        }
        let decoded = decode(segment);
        let value = decoded.trim();
        if !(SHORTEST..=LONGEST).contains(&value.chars().count()) {
            return false;
        }
        let hash = value_hash(value);
        self.typed.contains(&hash)
            || self.named.contains(&exact_hash(value))
            || (self.held.contains(&hash) && identifier(value))
    }
}

// An API version, `v2`, is never a value.
fn version(segment: &str) -> bool {
    segment.strip_prefix(['v', 'V']).is_some_and(|digits| {
        (1..=2).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn identifier(value: &str) -> bool {
    value.chars().any(char::is_alphabetic) && value.chars().any(|char| char.is_ascii_digit())
}

// The segment with its percent escapes undone, or as sent where they do not
// spell UTF-8.
fn decode(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if byte != b'%' {
            decoded.push(byte);
            at += 1;
            continue;
        }
        let pair = bytes.get(at + 1..at + 3).filter(|pair| pair.iter().all(u8::is_ascii_hexdigit));
        let Some(byte) = pair
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        else {
            return segment.to_owned();
        };
        decoded.push(byte);
        at += 3;
    }
    String::from_utf8(decoded).unwrap_or_else(|_| segment.to_owned())
}

// The recorder's hash of a value as compared: trimmed, lowercased, and its
// runs of whitespace one space.
fn value_hash(value: &str) -> String {
    let mut normal = String::from("v1:");
    let mut space = false;
    for char in value.trim().to_lowercase().chars() {
        if char.is_whitespace() {
            space = true;
            continue;
        }
        if space {
            normal.push(' ');
            space = false;
        }
        normal.push(char);
    }
    short(&sha256(normal.as_bytes()))
}

// The recorder's hash of a value exactly as written.
fn exact_hash(value: &str) -> String {
    short(&sha256(format!("x1:{value}").as_bytes()))
}

// The first eight bytes of a digest in hexadecimal, as the recorder keeps it.
fn short(digest: &[u8; 32]) -> String {
    digest[..8].iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

const ROUNDS: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const INITIAL: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

// SHA-256 (FIPS 180-4), written out since the adapter's one dependency is
// the SDK.
#[expect(clippy::many_single_char_names, reason = "the standard's names for the working words")]
fn sha256(message: &[u8]) -> [u8; 32] {
    let bits = u64::try_from(message.len()).unwrap_or(u64::MAX).wrapping_mul(8);
    let mut padded = message.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bits.to_be_bytes());

    let mut state = INITIAL;
    for block in padded.as_chunks::<64>().0 {
        let mut schedule = [0_u32; 64];
        for (word, bytes) in schedule.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for at in 16..64 {
            let (early, late) = (schedule[at - 15], schedule[at - 2]);
            let s0 = early.rotate_right(7) ^ early.rotate_right(18) ^ (early >> 3);
            let s1 = late.rotate_right(17) ^ late.rotate_right(19) ^ (late >> 10);
            schedule[at] =
                schedule[at - 16].wrapping_add(s0).wrapping_add(schedule[at - 7]).wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for (round, word) in ROUNDS.iter().zip(schedule) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let first =
                h.wrapping_add(s1).wrapping_add(choice).wrapping_add(*round).wrapping_add(word);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let second = s0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(first);
            d = c;
            c = b;
            b = a;
            a = first.wrapping_add(second);
        }
        for (held, worked) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *held = held.wrapping_add(worked);
        }
    }

    let mut digest = [0_u8; 32];
    for (bytes, word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *bytes = word.to_be_bytes();
    }
    digest
}
