//! Core logic for Word-Dasher: lexicon trie, ranking model, interval layout,
//! zooming dynamics and the two-stage editor state machine.
//!
//! This crate has **no GUI dependencies** so everything here is testable
//! headlessly; `dasher-app` provides the eframe/egui shell on top.

pub mod dynamics;
pub mod layout;
pub mod model;
pub mod state;
pub mod trie;
pub mod usage;

pub use dynamics::{DynamicsParams, StepOutcome, View};
pub use model::{Candidate, CandidateKind};
pub use state::{Editor, Stage};
pub use trie::Trie;
pub use usage::UsageStore;
