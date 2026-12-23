//! Locates a recording's steps, requests, and response shapes by line.
//!
//! The recording is already parsed, so the text is well-formed JSON: the
//! scan follows its structure for the byte span of each value and keeps
//! the members it is asked for, without reading any value.

use emery_sdk::survey::Lines;

// The lines of each step and each request of every scenario, and of each
// response shape, in the order the recording lists them.
#[derive(Default)]
pub struct Spans {
    pub steps: Vec<Vec<Lines>>,
    pub calls: Vec<Vec<Vec<Lines>>>,
    pub shapes: Vec<Lines>,
}

impl Spans {
    pub fn step(&self, scenario: usize, step: usize) -> Option<Lines> {
        self.steps.get(scenario)?.get(step).copied()
    }

    pub fn call(&self, scenario: usize, step: usize, call: usize) -> Option<Lines> {
        self.calls.get(scenario)?.get(step)?.get(call).copied()
    }

    pub fn shape(&self, shape: usize) -> Option<Lines> {
        self.shapes.get(shape).copied()
    }
}

// `None` where `text` is not one JSON value.
pub fn read(text: &str) -> Option<Spans> {
    let mut scan = Scan {
        bytes: text.as_bytes(),
        at: 0,
    };
    let root = scan.value()?;
    let starts: Vec<usize> =
        std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
    let lines = |node: &Node| Lines {
        start: line(&starts, node.start),
        end: line(&starts, node.end.saturating_sub(1)),
    };

    let mut spans = Spans::default();
    for scenario in root.items("scenarios") {
        let steps = scenario.items("steps");
        spans.steps.push(steps.iter().map(&lines).collect());
        spans.calls.push(
            steps.iter().map(|step| step.items("calls").iter().map(&lines).collect()).collect(),
        );
    }
    spans.shapes = root.items("shapes").iter().map(lines).collect();
    Some(spans)
}

// The 1-based line holding byte `at`.
fn line(starts: &[usize], at: usize) -> u32 {
    let index = starts.partition_point(|&start| start <= at);
    u32::try_from(index).unwrap_or(u32::MAX)
}

// A value's byte span and its children: an object's members, each under
// its name in `keys`, or an array's items, with no keys.
struct Node {
    start: usize,
    end: usize,
    keys: Vec<String>,
    children: Vec<Self>,
}

impl Node {
    // The items of the array under `key`, or none.
    fn items(&self, key: &str) -> &[Self] {
        let index = self.keys.iter().position(|name| name == key);
        index.and_then(|index| self.children.get(index)).map_or(&[], |array| &array.children)
    }
}

struct Scan<'t> {
    bytes: &'t [u8],
    at: usize,
}

impl Scan<'_> {
    fn value(&mut self) -> Option<Node> {
        self.space();
        let start = self.at;
        let (mut keys, mut children) = (Vec::new(), Vec::new());
        match self.bytes.get(self.at)? {
            b'{' => self.children(b'}', Some(&mut keys), &mut children)?,
            b'[' => self.children(b']', None, &mut children)?,
            b'"' => {
                self.string()?;
            }
            _ => self.scalar(),
        }
        Some(Node {
            start,
            end: self.at,
            keys,
            children,
        })
    }

    // The children of an object, named into `keys`, or of an array, up to `close`.
    fn children(
        &mut self, close: u8, mut keys: Option<&mut Vec<String>>, children: &mut Vec<Node>,
    ) -> Option<()> {
        self.at += 1;
        loop {
            self.space();
            match *self.bytes.get(self.at)? {
                byte if byte == close => {
                    self.at += 1;
                    return Some(());
                }
                b',' => self.at += 1,
                _ => {
                    if let Some(keys) = keys.as_deref_mut() {
                        keys.push(self.string()?);
                        self.space();
                        (self.bytes.get(self.at)? == &b':').then_some(())?;
                        self.at += 1;
                    }
                    children.push(self.value()?);
                }
            }
        }
    }

    // A string's raw text. The keys looked up hold no escape, so none is undone.
    fn string(&mut self) -> Option<String> {
        (self.bytes.get(self.at)? == &b'"').then_some(())?;
        self.at += 1;
        let start = self.at;
        loop {
            match self.bytes.get(self.at)? {
                b'\\' => self.at += 2,
                b'"' => break,
                _ => self.at += 1,
            }
        }
        let text = String::from_utf8_lossy(self.bytes.get(start..self.at)?).into_owned();
        self.at += 1;
        Some(text)
    }

    fn scalar(&mut self) {
        while let Some(byte) = self.bytes.get(self.at) {
            if matches!(byte, b',' | b'}' | b']') || byte.is_ascii_whitespace() {
                break;
            }
            self.at += 1;
        }
    }

    fn space(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
}
