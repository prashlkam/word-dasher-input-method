//! The two-stage editor state machine.
//!
//! Stage 1 (`Letters`): committing a letter starts a word and switches to
//! Stage 2. Stage 2 (`Words { prefix }`): committing a word emits it (plus a
//! space), records usage and returns to Stage 1; committing a letter narrows
//! the prefix; `AcceptPrefix` emits the raw prefix as a new word.
//! Every transition is undoable, including usage-count decrement.

use crate::model::CandidateKind;
use crate::usage::UsageStore;

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Stage {
    /// Stage 1: the alphabet canvas.
    #[default]
    Letters,
    /// Stage 2: ranked words starting with `prefix`.
    Words { prefix: String },
}

#[derive(Debug, Clone)]
enum HistoryEntry {
    /// Letters → Words{c}
    StartWord,
    /// Words{p} → Words{p+c}
    Refine,
    /// Words{prefix} → Letters, emitting `word + " "` and recording usage.
    Word { word: String, prefix: String },
    /// Words{prefix} → Letters via AcceptPrefix (word == prefix).
    Accept { word: String },
    /// Punctuation committed in Stage 1; stores the output before the edit.
    Punct { prev_output: String },
}

/// The editor: committed output text plus the current stage.
#[derive(Default)]
pub struct Editor {
    pub output: String,
    stage: Stage,
    /// Current page of word candidates in Stage 2.
    pub page: usize,
    history: Vec<HistoryEntry>,
}

impl Editor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    /// The partial word being composed ("" in Stage 1). Shown after `output`
    /// in the UI; it is only added to `output` once a word commits.
    pub fn composing(&self) -> &str {
        match &self.stage {
            Stage::Letters => "",
            Stage::Words { prefix } => prefix,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty() || self.page > 0
    }

    /// Apply a committed candidate. `total_pages` is the current page count
    /// from `stage2_candidates`, used by `More`.
    pub fn apply(&mut self, kind: &CandidateKind, usage: &mut UsageStore, total_pages: usize) {
        match (kind, self.stage.clone()) {
            (CandidateKind::Letter(c), Stage::Letters) => {
                self.stage = Stage::Words {
                    prefix: c.to_string(),
                };
                self.page = 0;
                self.history.push(HistoryEntry::StartWord);
            }
            (CandidateKind::Letter(c), Stage::Words { mut prefix }) => {
                prefix.push(*c);
                self.stage = Stage::Words { prefix };
                self.page = 0;
                self.history.push(HistoryEntry::Refine);
            }
            (CandidateKind::Word(w), Stage::Words { prefix }) => {
                self.output.push_str(w);
                self.output.push(' ');
                usage.record(w);
                self.history.push(HistoryEntry::Word {
                    word: w.clone(),
                    prefix,
                });
                self.stage = Stage::Letters;
                self.page = 0;
            }
            (CandidateKind::AcceptPrefix, Stage::Words { prefix }) => {
                self.output.push_str(&prefix);
                self.output.push(' ');
                // Recording the accepted prefix makes it a ranked personal
                // word from now on.
                usage.record(&prefix);
                self.history.push(HistoryEntry::Accept { word: prefix });
                self.stage = Stage::Letters;
                self.page = 0;
            }
            (CandidateKind::Punct(c), Stage::Letters) => {
                let prev_output = self.output.clone();
                if *c == ' ' {
                    self.output.push(' ');
                } else {
                    // ". " reads better than " . " — tuck punctuation against
                    // the previous word, then restore the trailing space.
                    if self.output.ends_with(' ') {
                        self.output.pop();
                    }
                    self.output.push(*c);
                    self.output.push(' ');
                }
                self.history.push(HistoryEntry::Punct { prev_output });
            }
            (CandidateKind::More, _) => {
                if total_pages > 0 {
                    self.page = (self.page + 1) % total_pages;
                }
            }
            // Word/AcceptPrefix in Stage 1 or Punct in Stage 2 are never
            // generated; ignore them defensively.
            _ => log::warn!("ignoring commit {kind:?} in stage {:?}", self.stage),
        }
    }

    /// Undo the most recent transition (zoom-out / backspace semantics).
    /// A non-zero page resets first so "…more" is escapable.
    pub fn undo(&mut self, usage: &mut UsageStore) {
        if self.page > 0 {
            self.page = 0;
            return;
        }
        let Some(entry) = self.history.pop() else {
            return;
        };
        match entry {
            HistoryEntry::StartWord => {
                self.stage = Stage::Letters;
            }
            HistoryEntry::Refine => {
                if let Stage::Words { prefix } = &mut self.stage {
                    prefix.pop();
                }
            }
            HistoryEntry::Word { word, prefix } => {
                self.truncate_word(&word);
                usage.unrecord(&word);
                self.stage = Stage::Words { prefix };
            }
            HistoryEntry::Accept { word } => {
                self.truncate_word(&word);
                usage.unrecord(&word);
                self.stage = Stage::Words { prefix: word };
            }
            HistoryEntry::Punct { prev_output } => {
                self.output = prev_output;
            }
        }
    }

    fn truncate_word(&mut self, word: &str) {
        let tail = format!("{word} ");
        if self.output.ends_with(&tail) {
            self.output.truncate(self.output.len() - tail.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letter(c: char) -> CandidateKind {
        CandidateKind::Letter(c)
    }

    #[test]
    fn full_word_cycle() {
        let mut e = Editor::new();
        let mut u = UsageStore::in_memory();
        e.apply(&letter('t'), &mut u, 1);
        assert_eq!(e.stage(), &Stage::Words { prefix: "t".into() });
        assert_eq!(e.composing(), "t");
        e.apply(&letter('h'), &mut u, 1);
        assert_eq!(e.composing(), "th");
        e.apply(&CandidateKind::Word("the".into()), &mut u, 1);
        assert_eq!(e.output, "the ");
        assert_eq!(e.stage(), &Stage::Letters);
        assert_eq!(u.count("the"), 1);
    }

    #[test]
    fn accept_prefix_records_new_word() {
        let mut e = Editor::new();
        let mut u = UsageStore::in_memory();
        e.apply(&letter('t'), &mut u, 1);
        e.apply(&letter('h'), &mut u, 1);
        e.apply(&letter('x'), &mut u, 1);
        e.apply(&CandidateKind::AcceptPrefix, &mut u, 1);
        assert_eq!(e.output, "thx ");
        assert_eq!(u.count("thx"), 1, "new word is ranked next time");
    }

    #[test]
    fn punctuation_tucks_against_previous_word() {
        let mut e = Editor::new();
        let mut u = UsageStore::in_memory();
        e.apply(&letter('h'), &mut u, 1);
        e.apply(&CandidateKind::Word("hi".into()), &mut u, 1);
        e.apply(&CandidateKind::Punct('.'), &mut u, 1);
        assert_eq!(e.output, "hi. ");
        e.undo(&mut u);
        assert_eq!(e.output, "hi ");
    }

    #[test]
    fn undo_reverses_everything_including_usage() {
        let mut e = Editor::new();
        let mut u = UsageStore::in_memory();
        e.apply(&letter('t'), &mut u, 1);
        e.apply(&letter('h'), &mut u, 1);
        e.apply(&CandidateKind::Word("the".into()), &mut u, 1);
        assert_eq!(u.count("the"), 1);

        e.undo(&mut u); // un-commit "the"
        assert_eq!(e.output, "");
        assert_eq!(
            e.stage(),
            &Stage::Words {
                prefix: "th".into()
            }
        );
        assert_eq!(u.count("the"), 0, "usage decremented on undo");

        e.undo(&mut u); // un-refine 'h'
        assert_eq!(e.stage(), &Stage::Words { prefix: "t".into() });
        e.undo(&mut u); // un-start 't'
        assert_eq!(e.stage(), &Stage::Letters);
        assert!(!e.can_undo());
        e.undo(&mut u); // empty history: no panic
    }

    #[test]
    fn more_pages_and_undo_resets_page_first() {
        let mut e = Editor::new();
        let mut u = UsageStore::in_memory();
        e.apply(&letter('t'), &mut u, 1);
        e.apply(&CandidateKind::More, &mut u, 3);
        assert_eq!(e.page, 1);
        e.apply(&CandidateKind::More, &mut u, 3);
        assert_eq!(e.page, 2);
        e.apply(&CandidateKind::More, &mut u, 3);
        assert_eq!(e.page, 0, "wraps");
        e.apply(&CandidateKind::More, &mut u, 3);
        e.undo(&mut u);
        assert_eq!(e.page, 0, "undo escapes paging first");
        assert_eq!(e.stage(), &Stage::Words { prefix: "t".into() });
    }

    #[test]
    fn refine_resets_page() {
        let mut e = Editor::new();
        let mut u = UsageStore::in_memory();
        e.apply(&letter('t'), &mut u, 1);
        e.apply(&CandidateKind::More, &mut u, 3);
        assert_eq!(e.page, 1);
        e.apply(&letter('h'), &mut u, 1);
        assert_eq!(e.page, 0);
    }

    #[test]
    fn invalid_commit_is_ignored() {
        let mut e = Editor::new();
        let mut u = UsageStore::in_memory();
        e.apply(&CandidateKind::Word("the".into()), &mut u, 1); // word in Stage 1
        assert_eq!(e.output, "");
        assert_eq!(e.stage(), &Stage::Letters);
    }
}
