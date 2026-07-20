//! Prefix trie over the bundled lexicon, mapping words to corpus frequencies.

use std::collections::BTreeMap;

#[derive(Default)]
struct Node {
    children: BTreeMap<char, Node>,
    freq: Option<u64>,
}

/// A prefix trie mapping lowercase words to corpus frequencies.
#[derive(Default)]
pub struct Trie {
    root: Node,
    len: usize,
}

impl Trie {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parse a "word<TAB>freq" per-line TSV (as bundled in `assets/words_en.txt`).
    /// Lines that are empty, start with `#`, or fail to parse are skipped.
    pub fn from_tsv(data: &str) -> Self {
        let mut trie = Self::new();
        for line in data.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split('\t');
            let word = match parts.next() {
                Some(w) if !w.is_empty() => w,
                _ => continue,
            };
            let freq = parts
                .next()
                .and_then(|f| f.trim().parse::<u64>().ok())
                .unwrap_or(1);
            trie.insert(&word.to_lowercase(), freq);
        }
        trie
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn insert(&mut self, word: &str, freq: u64) {
        let mut node = &mut self.root;
        for c in word.chars() {
            node = node.children.entry(c).or_default();
        }
        if node.freq.is_none() {
            self.len += 1;
        }
        node.freq = Some(freq);
    }

    pub fn freq(&self, word: &str) -> Option<u64> {
        self.node(word).and_then(|n| n.freq)
    }

    pub fn contains(&self, word: &str) -> bool {
        self.freq(word).is_some()
    }

    fn node(&self, prefix: &str) -> Option<&Node> {
        let mut node = &self.root;
        for c in prefix.chars() {
            node = node.children.get(&c)?;
        }
        Some(node)
    }

    /// All `(word, corpus_freq)` pairs whose word starts with `prefix`,
    /// in lexicographic order.
    pub fn words_with_prefix(&self, prefix: &str) -> Vec<(String, u64)> {
        let mut out = Vec::new();
        if let Some(node) = self.node(prefix) {
            let mut buf = prefix.to_string();
            collect(node, &mut buf, &mut out);
        }
        out
    }

    /// The set of next characters that continue `prefix` toward at least one word.
    pub fn next_letters(&self, prefix: &str) -> Vec<char> {
        self.node(prefix)
            .map(|n| n.children.keys().copied().collect())
            .unwrap_or_default()
    }
}

fn collect(node: &Node, buf: &mut String, out: &mut Vec<(String, u64)>) {
    if let Some(f) = node.freq {
        out.push((buf.clone(), f));
    }
    for (c, child) in &node.children {
        buf.push(*c);
        collect(child, buf, out);
        buf.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Trie {
        let mut t = Trie::new();
        t.insert("the", 100);
        t.insert("they", 60);
        t.insert("them", 50);
        t.insert("to", 90);
        t.insert("cat", 10);
        t
    }

    #[test]
    fn prefix_queries() {
        let t = sample();
        assert_eq!(t.len(), 5);
        let the: Vec<_> = t
            .words_with_prefix("the")
            .into_iter()
            .map(|(w, _)| w)
            .collect();
        assert_eq!(the, vec!["the", "them", "they"]);
        assert!(t.words_with_prefix("z").is_empty());
        assert_eq!(t.words_with_prefix("").len(), 5);
    }

    #[test]
    fn freq_and_contains() {
        let t = sample();
        assert_eq!(t.freq("the"), Some(100));
        assert!(!t.contains("th"));
        assert!(t.contains("cat"));
    }

    #[test]
    fn next_letters() {
        let t = sample();
        assert_eq!(t.next_letters("the"), vec!['m', 'y']);
        assert_eq!(t.next_letters("t"), vec!['h', 'o']);
        assert!(t.next_letters("cat").is_empty());
        assert!(t.next_letters("qq").is_empty());
    }

    #[test]
    fn from_tsv_is_tolerant() {
        let t = Trie::from_tsv("# comment\nthe\t100\n\nbad_line_no_freq\nto\tnot_a_number\n");
        assert_eq!(t.freq("the"), Some(100));
        // missing/unparsable freq defaults to 1 rather than dropping the word
        assert_eq!(t.freq("bad_line_no_freq"), Some(1));
        assert_eq!(t.freq("to"), Some(1));
    }

    #[test]
    fn reinsert_updates_freq_without_growing() {
        let mut t = sample();
        t.insert("the", 500);
        assert_eq!(t.len(), 5);
        assert_eq!(t.freq("the"), Some(500));
    }
}
