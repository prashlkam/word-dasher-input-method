//! Candidate generation and ranking.
//!
//! Stage 1 (letters): the alphabet weighted by English unigram frequency,
//! plus a few punctuation nodes.
//!
//! Stage 2 (words): lexicon + personal words matching the current prefix,
//! ranked by `(usage count desc, corpus freq desc, alphabetical)` — the
//! user's own usage always dominates, so the words they pick most often sit
//! at the top of the column with the biggest boxes.

use crate::trie::Trie;
use crate::usage::UsageStore;

/// English letter unigram frequencies (percent), used to size Stage-1 boxes.
pub const LETTER_FREQS: [(char, f64); 26] = [
    ('a', 8.17),
    ('b', 1.49),
    ('c', 2.78),
    ('d', 4.25),
    ('e', 12.70),
    ('f', 2.23),
    ('g', 2.02),
    ('h', 6.09),
    ('i', 6.97),
    ('j', 0.15),
    ('k', 0.77),
    ('l', 4.03),
    ('m', 2.41),
    ('n', 6.75),
    ('o', 7.51),
    ('p', 1.93),
    ('q', 0.10),
    ('r', 5.99),
    ('s', 6.33),
    ('t', 9.06),
    ('u', 2.76),
    ('v', 0.98),
    ('w', 2.36),
    ('x', 0.15),
    ('y', 1.97),
    ('z', 0.07),
];

/// Words shown per page in Stage 2 before "…more" paging kicks in.
pub const WORDS_PER_PAGE: usize = 14;

#[derive(Debug, Clone, PartialEq)]
pub enum CandidateKind {
    /// A letter: starts a word in Stage 1, refines the prefix in Stage 2.
    Letter(char),
    /// A complete word (Stage 2). Committing it emits `word + " "`.
    Word(String),
    /// Punctuation / space (Stage 1 only). Committed directly to the output.
    Punct(char),
    /// Accept the current prefix verbatim as a (possibly new) word.
    AcceptPrefix,
    /// Page to the next batch of word candidates.
    More,
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub kind: CandidateKind,
    /// Un-normalised layout weight (bigger = taller box).
    pub weight: f64,
    /// The user's usage count, carried along for display (colour intensity).
    pub usage: u32,
}

impl Candidate {
    fn new(kind: CandidateKind, weight: f64) -> Self {
        Self {
            kind,
            weight,
            usage: 0,
        }
    }

    /// The label painted on the box.
    pub fn label(&self) -> String {
        match &self.kind {
            CandidateKind::Letter(c) => c.to_string(),
            CandidateKind::Word(w) => w.clone(),
            CandidateKind::Punct(' ') => "␣".to_string(),
            CandidateKind::Punct(c) => c.to_string(),
            CandidateKind::AcceptPrefix => "✓ accept".to_string(),
            CandidateKind::More => "… more".to_string(),
        }
    }
}

/// Stage 1: the alphabet (sized by letter frequency) plus space & punctuation.
pub fn stage1_candidates() -> Vec<Candidate> {
    let mut out: Vec<Candidate> = LETTER_FREQS
        .iter()
        .map(|&(c, f)| Candidate::new(CandidateKind::Letter(c), f))
        .collect();
    for (c, w) in [(' ', 1.6), ('.', 0.9), (',', 0.9), ('?', 0.4), ('!', 0.4)] {
        out.push(Candidate::new(CandidateKind::Punct(c), w));
    }
    out
}

/// One ranked word candidate before pagination.
struct RankedWord {
    word: String,
    corpus: u64,
    usage: u32,
}

/// Stage 2 candidates for `prefix`: `(candidates, total_pages)`.
///
/// The word portion of the column is the requested page of the ranked list.
/// A letter-refinement row (every letter, with letters that lead to matches
/// weighted much higher) and an "accept prefix" node are always present so
/// any string remains typeable; "…more" appears when there are more pages.
pub fn stage2_candidates(
    prefix: &str,
    trie: &Trie,
    usage: &UsageStore,
    page: usize,
) -> (Vec<Candidate>, usize) {
    // 1. Gather matches from the lexicon and from personal (usage-only) words.
    let mut ranked: Vec<RankedWord> = trie
        .words_with_prefix(prefix)
        .into_iter()
        .map(|(word, corpus)| RankedWord {
            usage: usage.count(&word),
            word,
            corpus,
        })
        .collect();
    for (word, count) in usage.iter() {
        if word.starts_with(prefix) && !trie.contains(word) {
            ranked.push(RankedWord {
                word: word.to_string(),
                corpus: 0,
                usage: count,
            });
        }
    }

    // 2. Rank: usage count dominates, corpus frequency breaks ties, then A–Z.
    ranked.sort_by(|a, b| {
        b.usage
            .cmp(&a.usage)
            .then(b.corpus.cmp(&a.corpus))
            .then(a.word.cmp(&b.word))
    });

    let total_pages = ranked.len().div_ceil(WORDS_PER_PAGE).max(1);
    let page = page % total_pages;
    let page_words: Vec<&RankedWord> = ranked
        .iter()
        .skip(page * WORDS_PER_PAGE)
        .take(WORDS_PER_PAGE)
        .collect();

    // 3. Convert scores to smoothed box weights, normalised so the word block
    //    takes ~70% of the column when words exist.
    let raw: Vec<f64> = page_words
        .iter()
        .map(|r| (r.usage as f64 + 1.0) * (1.0 + (r.corpus as f64).ln_1p()))
        .collect();
    let raw_sum: f64 = raw.iter().sum();
    let word_mass = if page_words.is_empty() { 0.0 } else { 0.70 };

    let mut out: Vec<Candidate> = Vec::new();
    for (r, w) in page_words.iter().zip(&raw) {
        let mut c = Candidate::new(CandidateKind::Word(r.word.clone()), word_mass * w / raw_sum);
        c.usage = r.usage;
        out.push(c);
    }

    // 4. Letter-refinement row: all 26 letters so unknown words stay typeable;
    //    letters that actually continue toward a match get most of the mass.
    let matched = trie.next_letters(prefix);
    let letter_mass = 1.0 - word_mass - 0.08; // leave 5% accept + 3% more
    let matched_share = if matched.is_empty() { 0.0 } else { 0.75 };
    let matched_freq_sum: f64 = LETTER_FREQS
        .iter()
        .filter(|(c, _)| matched.contains(c))
        .map(|(_, f)| f)
        .sum();
    let unmatched_freq_sum: f64 = LETTER_FREQS
        .iter()
        .filter(|(c, _)| !matched.contains(c))
        .map(|(_, f)| f)
        .sum();
    for &(c, f) in &LETTER_FREQS {
        let w = if matched.contains(&c) {
            letter_mass * matched_share * f / matched_freq_sum
        } else if unmatched_freq_sum > 0.0 {
            letter_mass * (1.0 - matched_share) * f / unmatched_freq_sum
        } else {
            0.0
        };
        out.push(Candidate::new(CandidateKind::Letter(c), w));
    }

    out.push(Candidate::new(CandidateKind::AcceptPrefix, 0.05));
    if total_pages > 1 {
        out.push(Candidate::new(CandidateKind::More, 0.03));
    }
    (out, total_pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trie() -> Trie {
        let mut t = Trie::new();
        t.insert("the", 1000);
        t.insert("they", 400);
        t.insert("them", 300);
        t.insert("then", 300);
        t.insert("time", 500);
        t.insert("take", 200);
        t
    }

    fn words_of(cands: &[Candidate]) -> Vec<String> {
        cands
            .iter()
            .filter_map(|c| match &c.kind {
                CandidateKind::Word(w) => Some(w.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn stage1_has_all_letters_sized_by_freq() {
        let c = stage1_candidates();
        let e = c
            .iter()
            .find(|c| c.kind == CandidateKind::Letter('e'))
            .unwrap();
        let z = c
            .iter()
            .find(|c| c.kind == CandidateKind::Letter('z'))
            .unwrap();
        assert!(e.weight > z.weight);
        assert_eq!(
            c.iter()
                .filter(|c| matches!(c.kind, CandidateKind::Letter(_)))
                .count(),
            26
        );
    }

    #[test]
    fn unused_words_rank_by_corpus_freq() {
        let u = UsageStore::in_memory();
        let (c, _) = stage2_candidates("t", &trie(), &u, 0);
        let words = words_of(&c);
        assert_eq!(words[0], "the");
        assert_eq!(words[1], "time");
        // corpus tie at 300 → alphabetical
        let them = words.iter().position(|w| w == "them").unwrap();
        let then = words.iter().position(|w| w == "then").unwrap();
        assert!(them < then);
    }

    #[test]
    fn usage_count_dominates_corpus_freq() {
        let mut u = UsageStore::in_memory();
        u.record("take"); // corpus 200, the weakest word
        u.record("take");
        u.record("time"); // 1 use
        let (c, _) = stage2_candidates("t", &trie(), &u, 0);
        let words = words_of(&c);
        assert_eq!(
            words[..3],
            ["take".to_string(), "time".to_string(), "the".to_string()],
            "2 uses > 1 use > corpus-only regardless of corpus freq"
        );
        // used words also get bigger boxes than unused ones
        let take_w = c
            .iter()
            .find(|c| c.kind == CandidateKind::Word("take".into()))
            .unwrap()
            .weight;
        let the_w = c
            .iter()
            .find(|c| c.kind == CandidateKind::Word("the".into()))
            .unwrap()
            .weight;
        assert!(take_w > the_w);
    }

    #[test]
    fn personal_words_absent_from_lexicon_appear() {
        let mut u = UsageStore::in_memory();
        u.record("thx"); // accepted via AcceptPrefix in a past session
        let (c, _) = stage2_candidates("th", &trie(), &u, 0);
        let words = words_of(&c);
        assert_eq!(
            words[0], "thx",
            "used personal word outranks unused lexicon words"
        );
    }

    #[test]
    fn refinement_covers_all_letters_and_favours_matches() {
        let u = UsageStore::in_memory();
        let (c, _) = stage2_candidates("th", &trie(), &u, 0);
        let letters: Vec<&Candidate> = c
            .iter()
            .filter(|c| matches!(c.kind, CandidateKind::Letter(_)))
            .collect();
        assert_eq!(
            letters.len(),
            26,
            "every letter present → any word typeable"
        );
        let we = letters
            .iter()
            .find(|c| c.kind == CandidateKind::Letter('e'))
            .unwrap()
            .weight; // 'e' continues th→the
        let wq = letters
            .iter()
            .find(|c| c.kind == CandidateKind::Letter('q'))
            .unwrap()
            .weight;
        assert!(we > wq * 10.0);
    }

    #[test]
    fn unknown_prefix_still_offers_letters_and_accept() {
        let u = UsageStore::in_memory();
        let (c, pages) = stage2_candidates("zq", &trie(), &u, 0);
        assert_eq!(pages, 1);
        assert!(words_of(&c).is_empty());
        assert!(c.iter().any(|c| c.kind == CandidateKind::AcceptPrefix));
        assert_eq!(
            c.iter()
                .filter(|c| matches!(c.kind, CandidateKind::Letter(_)))
                .count(),
            26
        );
    }

    #[test]
    fn paging() {
        let mut t = Trie::new();
        for i in 0..30 {
            t.insert(&format!("word{i:02}"), 30 - i as u64);
        }
        let u = UsageStore::in_memory();
        let (c0, pages) = stage2_candidates("w", &t, &u, 0);
        assert_eq!(pages, 30usize.div_ceil(WORDS_PER_PAGE));
        assert!(c0.iter().any(|c| c.kind == CandidateKind::More));
        let (c1, _) = stage2_candidates("w", &t, &u, 1);
        assert_ne!(words_of(&c0), words_of(&c1));
        // page index wraps
        let (c_wrap, _) = stage2_candidates("w", &t, &u, pages);
        assert_eq!(words_of(&c0), words_of(&c_wrap));
    }
}
