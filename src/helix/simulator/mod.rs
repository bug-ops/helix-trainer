//! Helix text editor simulator using helix-core primitives
//!
//! This module provides a `HelixSimulator` that uses the helix-core library
//! for text editing operations. It ensures unicode-correct handling of
//! graphemes, supports multi-cursor operations, and maintains undo history.
//!
//! # Type-Safe Modes
//!
//! The simulator uses the typestate pattern to enforce mode-specific operations
//! at compile time. See the `mode` module for details. Insert mode carries an
//! [`InsertSession`]: everything from the command that entered it to `Escape` is
//! one undo step.

pub mod command_line;
pub mod commands;
mod composed_changes;
pub mod find_state;
mod insert_mode;
mod insert_session;
mod macro_replay;
mod mode;
pub(crate) mod pairs;
pub mod register_file;
use crate::helix::InsertInput;
use crate::helix::keys::macro_text;
use crate::helix::normal_command::NormalCommand;
use crate::limits::MAX_LIVE_DOCUMENT_CHARS;
use crossterm::event::KeyEvent;
use undo::HistoryEntry;
pub mod search_state;
pub mod snapshot;
mod undo;
pub mod view_state;

#[cfg(test)]
mod tests;

use crate::helix::error::SimulatorError;
use crate::helix::indent::IndentUnit;
use crate::helix::language::{Language, LanguageRules};
use crate::helix::macro_recorder::MacroRecorder;
use crate::helix::register::Register;
use crate::helix::repeat::{RecordedInsert, RepeatBuffer};

use composed_changes::ComposedChanges;
use helix_core::auto_pairs::AutoPairs;
use helix_core::graphemes::next_grapheme_boundary;
use helix_core::line_ending::auto_detect_line_ending;
use helix_core::{ChangeSet, LineEnding, Operation, Range, Rope, Selection, Transaction};
use mode::Session;

// Re-export mode typestate markers
pub use mode::{EditorMode, InsertMode, ModeKind, NormalMode};

// Re-export state types
pub use command_line::CommandLine;
pub use find_state::FindState;
pub use insert_mode::InsertCommand;
pub use insert_session::{InsertEntryCommand, InsertSession};
pub use register_file::RegisterFile;
pub use search_state::{SearchDirection, SearchState};
pub(crate) use snapshot::sorted_ends;
pub use snapshot::{
    EditorDisplay, EditorSnapshot, SelectionBounds, SerializableRange, SnapshotError,
};
pub use view_state::ViewState;

// Re-export old Mode enum for backward compatibility during migration
pub use Mode::*;

/// Maximum recursion depth for repeat command to prevent infinite loops
/// This allows for reasonable chaining (e.g., recording a repeat within a macro)
/// while preventing stack overflow from accidental infinite recursion
const MAX_REPEAT_DEPTH: usize = 100;

/// Length in characters of the document `changes` produces.
fn len_after(changes: &ChangeSet) -> usize {
    changes
        .changes()
        .iter()
        .map(|operation| match operation {
            Operation::Retain(chars) => *chars,
            Operation::Insert(text) => text.chars().count(),
            Operation::Delete(_) => 0,
        })
        .sum()
}

/// Refuse a document of `chars` characters when it is over the live size cap.
pub(super) fn check_document_len(chars: usize) -> Result<(), SimulatorError> {
    if chars > MAX_LIVE_DOCUMENT_CHARS {
        return Err(SimulatorError::DocumentTooLarge {
            max: MAX_LIVE_DOCUMENT_CHARS,
        });
    }
    Ok(())
}

/// Editor mode (Normal or Insert)
///
/// Controls which operations are available and how input is interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Normal mode: execute commands
    Normal,
    /// Insert mode: insert characters
    Insert,
}

/// Helix editor simulator using helix-core text primitives
///
/// Provides a faithful simulation of Helix editor operations with proper
/// unicode handling, undo/redo support, and multi-cursor awareness.
///
/// # Generic Parameter
///
/// The `M` type parameter represents the editor mode using the typestate pattern:
/// - `HelixSimulator<NormalMode>` - Normal mode (default)
/// - `HelixSimulator<InsertMode>` - Insert mode
///
/// Mode-specific methods are only available in the appropriate mode,
/// enforced at compile time.
#[derive(Clone)]
pub struct HelixSimulator<M: EditorMode = NormalMode> {
    /// Text buffer (using Rope for efficient edits)
    pub(super) doc: Rope,

    /// Current selection(s) with head and anchor positions
    pub(super) selection: Selection,

    /// Undo history stack storing the document and selection from
    /// immediately before each applied transaction.
    pub(super) history: Vec<HistoryEntry>,

    /// Redo stack storing the document and selection each `undo` moves away
    /// from, so `redo` can restore them. Cleared whenever a new transaction
    /// is applied, matching standard editor undo/redo semantics.
    pub(super) redo_stack: Vec<HistoryEntry>,

    /// Named registers for yank, paste, and replace operations
    ///
    /// Plain `y`/`p`/`P`/`R` (with no `"<reg>` prefix) read and write the
    /// unnamed register; see [`RegisterFile`].
    pub(super) registers: RegisterFile,

    /// Repeat buffer for recording and replaying actions
    pub(super) repeat_buffer: RepeatBuffer,

    /// Macro recorder for `Q`/`q` recording and replay
    ///
    /// Lives on the generic `HelixSimulator<M>`, not `NormalMode`-only, and
    /// is threaded across every mode-transition struct literal so that
    /// recording survives an Insert-mode excursion inside a macro.
    pub(super) macro_recorder: MacroRecorder,

    /// Select (extend) mode: motions extend the selection instead of moving it
    ///
    /// Only meaningful in Normal mode (`v` toggles it, Esc and the editing
    /// commands of `exits_select_mode` clear it) and always false in Insert mode.
    pub(super) select_mode: bool,

    /// Indent unit of the document, used by `>`, `<`, `Tab` and new lines
    pub(super) indent_unit: IndentUnit,

    /// Language rules for `J` comment tokens and the `o`/`O`/Enter indent rule
    pub(super) language: &'static LanguageRules,

    /// The language's auto-pairs as the Helix hook consumes them
    pub(super) auto_pairs: AutoPairs,

    /// The document's line ending, detected once from the initial text so that
    /// deleting every line break does not change it, as in `hx`
    pub(super) line_ending: LineEnding,

    /// Flag to prevent recording during repeat execution
    pub(super) is_repeating: bool,

    /// Current recursion depth for repeat command (protects against infinite loops)
    pub(super) repeat_depth: usize,

    /// Search state for /, ?, n, N, *, Alt-* commands
    pub(super) search_state: SearchState,

    /// View state for z, zt, zb, zm, zj, zk commands
    pub(super) view_state: ViewState,

    /// Find state for f/F/t/T and Alt-. commands
    pub(super) find_state: FindState,

    /// Composition of the edits made while an Insert-entering command runs,
    /// so the Insert session can start from them; `None` the rest of the time.
    pub(super) entry_changes: Option<ComposedChanges>,

    /// What the mode carries between commands: nothing in Normal mode, the
    /// open Insert session in Insert mode
    pub(super) session: M::Session,
}

// Methods available in ALL modes
impl<M: EditorMode> HelixSimulator<M> {
    /// Get current editor mode name
    pub fn mode_name(&self) -> &'static str {
        M::name()
    }

    /// Create an `EditorSnapshot` from current simulator state.
    ///
    /// This is the preferred way to capture simulator state for:
    /// - Comparison with target state
    /// - Serialization/persistence
    /// - Test assertions
    pub fn to_snapshot(&self) -> EditorSnapshot {
        EditorSnapshot::from_helix(&self.doc, &self.selection)
    }

    /// Get display facade for UI rendering.
    ///
    /// The display facade provides row/col conversion from char offsets
    /// without copying data. Use this at the UI boundary for rendering.
    pub fn display(&self) -> EditorDisplay<'_> {
        EditorDisplay::new(&self.doc, &self.selection)
    }

    /// Check if simulator state matches a target snapshot.
    ///
    /// Used for completion checking. Performs order-independent
    /// selection comparison for multi-cursor scenarios.
    pub fn matches_snapshot(&self, target: &EditorSnapshot) -> bool {
        self.to_snapshot().matches(target)
    }

    /// Check if simulator state matches another simulator.
    ///
    /// Convenience method for direct simulator-to-simulator comparison.
    pub fn matches<N: EditorMode>(&self, other: &HelixSimulator<N>) -> bool {
        let self_snap = self.to_snapshot();
        let other_snap = other.to_snapshot();
        self_snap.matches(&other_snap)
    }

    /// Get a reference to the repeat buffer
    ///
    /// Allows inspection of the last recorded action for debugging or testing.
    pub fn repeat_buffer(&self) -> &RepeatBuffer {
        &self.repeat_buffer
    }

    /// Whether a `Q`/`q` macro is currently being recorded
    pub fn is_recording_macro(&self) -> bool {
        self.macro_recorder.is_recording()
    }

    /// `Q`: stop the recording in progress and store it, or start one for `register`
    ///
    /// A recording is stored in the register it was started for, whichever
    /// register is named when it stops.
    ///
    /// # Errors
    ///
    /// [`SimulatorError::ReadOnlyRegister`] when asked to record into `%`, `#` or `.`.
    pub(super) fn toggle_macro_recording(
        &mut self,
        register: Register,
    ) -> Result<(), SimulatorError> {
        match self.macro_recorder.stop() {
            Some((target, keys)) => self.registers.set(target, macro_text::encode(&keys)),
            None => self.macro_recorder.start(register.write_target()?),
        }
        Ok(())
    }

    /// Adopt `language`, taking the indent unit from the current text when it
    /// reveals one and from the language table otherwise
    pub(super) fn set_language(&mut self, language: &'static LanguageRules) {
        self.language = language;
        self.auto_pairs = AutoPairs::new(language.auto_pairs);
        self.indent_unit = IndentUnit::detect(&self.doc).unwrap_or(language.indent_unit);
    }

    /// Store `selection` as Helix holds it: ranges widened to whole graphemes
    /// and merged where they then overlap. A point cursor stays a point.
    pub(super) fn set_aligned_selection(&mut self, selection: Selection) {
        let text = self.doc.slice(..);
        self.selection = selection.transform(|range| range.grapheme_aligned(text));
    }

    /// The selection an edit or a yank acts on, as Helix holds it: a point
    /// cursor covers the whole grapheme under it (nothing at the document
    /// end), and ranges that then overlap merge.
    pub(super) fn covered_selection(&self) -> Selection {
        self.selection.clone().ensure_invariants(self.doc.slice(..))
    }

    /// Apply a transaction, save history and update the selection
    ///
    /// The selection afterwards is the one the transaction carries
    /// ([`Transaction::with_selection`]); a transaction that carries none maps
    /// the current selection through its changes, so no command can leave a
    /// range past the document end.
    ///
    /// # Errors
    ///
    /// [`SimulatorError::DocumentTooLarge`] when the result would exceed the
    /// live size cap; nothing changes then. Every edit that can grow the
    /// document goes through here.
    ///
    /// No-op transactions (empty change set) record no history entry: they
    /// leave the document unchanged, so recording them would create a
    /// spurious undo step and needlessly discard valid redo history.
    pub(super) fn apply_transaction(
        &mut self,
        transaction: &Transaction,
    ) -> Result<(), SimulatorError> {
        check_document_len(len_after(transaction.changes()))?;
        self.commit_transaction(transaction);
        Ok(())
    }

    /// [`Self::apply_transaction`] for an edit that only removes text, which
    /// the size cap cannot refuse.
    pub(super) fn apply_deletion(&mut self, transaction: &Transaction) {
        debug_assert!(len_after(transaction.changes()) <= self.doc.len_chars());
        self.commit_transaction(transaction);
    }

    fn commit_transaction(&mut self, transaction: &Transaction) {
        let selection = transaction
            .selection()
            .cloned()
            .unwrap_or_else(|| self.selection.clone().map(transaction.changes()));
        if !transaction.changes().is_empty() {
            self.session.record_change(
                &mut self.history,
                &mut self.redo_stack,
                transaction.changes(),
                || HistoryEntry {
                    doc: self.doc.clone(),
                    selection: self.selection.clone(),
                    edit_end: undo::edit_end(transaction.changes(), self.selection.primary()),
                },
            );
            if let Some(entry_changes) = &mut self.entry_changes {
                entry_changes.push(transaction.changes().clone());
            }
            transaction.apply(&mut self.doc);
        }
        self.selection = selection;
        debug_assert!(
            self.selection_in_bounds(),
            "selection {:?} exceeds the document length {}",
            self.selection,
            self.doc.len_chars()
        );
    }

    /// Whether every range of the selection lies inside the document
    fn selection_in_bounds(&self) -> bool {
        let len = self.doc.len_chars();
        self.selection
            .ranges()
            .iter()
            .all(|range| range.anchor <= len && range.head <= len)
    }
}

impl<M: EditorMode> HelixSimulator<M> {
    /// Move every field into a simulator of mode `N` carrying `session`.
    ///
    /// Select mode never survives a mode change. The old session is dropped.
    fn into_mode<N: EditorMode>(self, session: N::Session) -> HelixSimulator<N> {
        HelixSimulator {
            doc: self.doc,
            selection: self.selection,
            history: self.history,
            redo_stack: self.redo_stack,
            registers: self.registers,
            repeat_buffer: self.repeat_buffer,
            select_mode: false,
            indent_unit: self.indent_unit,
            language: self.language,
            auto_pairs: self.auto_pairs,
            line_ending: self.line_ending,
            is_repeating: self.is_repeating,
            repeat_depth: self.repeat_depth,
            search_state: self.search_state,
            view_state: self.view_state,
            find_state: self.find_state,
            macro_recorder: self.macro_recorder,
            entry_changes: None,
            session,
        }
    }
}

// Methods ONLY available in NormalMode
impl HelixSimulator<NormalMode> {
    /// Create a new simulator with initial content (starts in Normal mode)
    #[expect(
        clippy::needless_pass_by_value,
        reason = "public constructor called with owned Strings throughout; the signature is the established API"
    )]
    pub fn new(content: String) -> Self {
        Self::with_state(Rope::from(content.as_str()), Selection::point(0))
    }

    /// A Normal-mode simulator over `doc` with `selection` and default everything else
    fn with_state(doc: Rope, selection: Selection) -> Self {
        let line_ending = auto_detect_line_ending(&doc).unwrap_or(LineEnding::LF);
        Self {
            line_ending,
            doc,
            selection,
            history: Vec::new(),
            redo_stack: Vec::new(),
            registers: RegisterFile::new(),
            repeat_buffer: RepeatBuffer::new(),
            select_mode: false,
            indent_unit: IndentUnit::DEFAULT,
            language: &LanguageRules::PLAIN,
            auto_pairs: AutoPairs::new(LanguageRules::PLAIN.auto_pairs),
            is_repeating: false,
            repeat_depth: 0,
            search_state: SearchState::new(),
            view_state: ViewState::new(),
            find_state: FindState::new(),
            macro_recorder: MacroRecorder::new(),
            entry_changes: None,
            session: (),
        }
    }

    /// Create a new simulator from an `EditorSnapshot` (starts in Normal mode)
    ///
    /// This is the preferred way to initialize from serialized state.
    /// Uses char offsets directly, without row/col conversion. The view starts
    /// with the cursor inside it, as in `hx`.
    pub fn from_snapshot(snapshot: &EditorSnapshot) -> Self {
        let rope = Rope::from(snapshot.content());
        let selection = snapshot.to_helix_selection();

        let mut sim = Self::with_state(rope, selection);
        commands::view::ensure_cursor_in_view(&mut sim);
        sim
    }

    /// Transition to Insert mode without running an entering command
    ///
    /// Collapses every range to a point cursor at its head and opens an
    /// Insert session (see [`InsertSession`]) whose edits form one undo step.
    /// Commands that enter Insert mode go through [`Self::begin_insert`]
    /// instead.
    pub fn enter_insert_mode(mut self) -> HelixSimulator<InsertMode> {
        let saved_redo = std::mem::take(&mut self.redo_stack);
        let session = InsertSession::new(
            self.history.len(),
            saved_redo,
            insert_session::SessionChange::Pristine(insert_session::EntrySelection {
                cursor: self.collapse_to_points(),
                restore: self.selection.clone(),
            }),
            insert_session::InsertEntry::Other,
            ComposedChanges::new(ChangeSet::new(self.doc.slice(..))),
        );
        self.into_mode(session)
    }

    /// Collapse every range to a point at its head and return the selection
    fn collapse_to_points(&mut self) -> Selection {
        self.selection = self
            .selection
            .clone()
            .transform(|range| Range::point(range.head));
        self.selection.clone()
    }

    /// Get a reference to the search state
    pub fn search_state(&self) -> &SearchState {
        &self.search_state
    }

    /// Get a reference to the view state
    pub fn view_state(&self) -> &ViewState {
        &self.view_state
    }
}

// Methods ONLY available in InsertMode
impl HelixSimulator<InsertMode> {
    /// Transition to Normal mode, closing the Insert session
    ///
    /// Strips an auto-indent nothing was typed after, then records the whole
    /// session as one undo step (none when the document is unchanged, which
    /// leaves the redo history alone). After `a`, the selection runs from
    /// where the original selection started through the inserted text.
    pub fn exit_insert_mode(mut self) -> HelixSimulator<NormalMode> {
        self.strip_unused_auto_indent();
        let entry = self
            .session
            .close(&self.doc, &mut self.history, &mut self.redo_stack);
        match entry {
            insert_session::InsertEntry::Append { anchors } => self.select_inserted_text(&anchors),
            insert_session::InsertEntry::Insert { ranges } => self.restore_entry_ranges(&ranges),
            insert_session::InsertEntry::Other => {}
        }
        self.into_mode(())
    }

    /// Give each cursor back the range Helix holds for it. Cursors that
    /// merged during the session leave fewer cursors than ranges: each cursor
    /// takes the first range whose head is not past it, and keeps its point
    /// when there is none.
    fn restore_entry_ranges(&mut self, ranges: &[Range]) {
        let mut pending = ranges.iter().copied().peekable();
        let restored: Vec<Range> = self
            .selection
            .ranges()
            .iter()
            .map(|cursor| {
                let first = pending.peek().copied().filter(|r| r.head <= cursor.head);
                while pending.next_if(|r| r.head <= cursor.head).is_some() {}
                first.unwrap_or(*cursor)
            })
            .collect();
        let primary = self
            .selection
            .primary_index()
            .min(restored.len().saturating_sub(1));
        self.selection = Selection::new(restored.into(), primary);
    }

    /// Select, per range, from its anchor to the cursor; a single grapheme is
    /// a plain cursor
    fn select_inserted_text(&mut self, anchors: &[usize]) {
        let slice = self.doc.slice(..);
        // Cursors that merged during the session leave fewer ranges than
        // anchors: each cursor takes the first anchor not past it.
        let mut pending = anchors.iter().copied().peekable();
        let ranges: Vec<Range> = self
            .selection
            .ranges()
            .iter()
            .map(|range| {
                let anchor = pending
                    .peek()
                    .copied()
                    .filter(|&anchor| anchor <= range.head)
                    .unwrap_or(range.head);
                while pending.next_if(|&past| past <= range.head).is_some() {}
                if range.head == next_grapheme_boundary(slice, anchor) {
                    Range::point(anchor)
                } else {
                    Range::new(anchor, range.head)
                }
            })
            .collect();
        let primary = self
            .selection
            .primary_index()
            .min(ranges.len().saturating_sub(1));
        self.selection = Selection::new(ranges.into(), primary);
    }
}

/// Runtime mode-switching wrapper for `HelixSimulator`
///
/// This enum allows dynamic mode switching while maintaining the compile-time
/// safety of the typed simulators internally. Use this when you need to store
/// a simulator that can change modes at runtime (e.g., in `GameSession`).
#[derive(Clone)]
pub enum AnyModeSimulator {
    /// Simulator in Normal mode
    Normal(HelixSimulator<NormalMode>),
    /// Simulator in Insert mode
    Insert(HelixSimulator<InsertMode>),
}

impl AnyModeSimulator {
    /// Create a new simulator in Normal mode
    pub fn new(content: String) -> Self {
        Self::Normal(HelixSimulator::new(content))
    }

    /// Check if currently in Insert mode
    pub fn is_insert_mode(&self) -> bool {
        matches!(self, Self::Insert(_))
    }

    /// Whether a `Q`/`q` macro is currently being recorded
    pub fn is_recording_macro(&self) -> bool {
        match self {
            Self::Normal(sim) => sim.is_recording_macro(),
            Self::Insert(sim) => sim.is_recording_macro(),
        }
    }

    /// Get current mode as enum
    pub fn mode(&self) -> Mode {
        match self {
            Self::Normal(_) => Mode::Normal,
            Self::Insert(_) => Mode::Insert,
        }
    }

    /// Get the current mode as a [`ModeKind`] for exhaustive matching
    pub fn mode_kind(&self) -> ModeKind {
        match self {
            Self::Normal(sim) if sim.select_mode => ModeKind::Select,
            Self::Normal(_) => ModeKind::Normal,
            Self::Insert(_) => ModeKind::Insert,
        }
    }

    /// Declare the content language of the edited document
    ///
    /// The indent unit is auto-detected from the current text (as `hx` does)
    /// and falls back to the language table. The language also selects the
    /// comment tokens `J` strips and the bracket/comment rule `o`/`O`/Enter
    /// use for the new line's indent. A simulator never given a language uses
    /// [`LanguageRules::PLAIN`].
    #[must_use]
    pub fn with_language(mut self, language: Language) -> Self {
        let rules = language.rules();
        match &mut self {
            Self::Normal(sim) => sim.set_language(rules),
            Self::Insert(sim) => sim.set_language(rules),
        }
        self
    }

    /// Get current mode name
    pub fn mode_name(&self) -> &'static str {
        match self {
            Self::Normal(sim) if sim.select_mode => "SELECT",
            Self::Normal(_) => NormalMode::name(),
            Self::Insert(_) => InsertMode::name(),
        }
    }

    /// Execute a command, handling mode transitions
    ///
    /// # Errors
    ///
    /// Returns a [`SimulatorError`] if the command does not exist or fails.
    pub fn execute_command(&mut self, cmd: &str) -> Result<(), SimulatorError> {
        self.player_action(
            |mode| typed_keys_of(mode, cmd, || InsertInput::parse(cmd)),
            |sim| commands::execute_command_any_mode(sim, cmd),
        )
    }

    /// Execute typed Insert-mode input, handling the transition back to Normal mode.
    ///
    /// The typed counterpart of [`AnyModeSimulator::execute_command`] for
    /// callers that already know the input is Insert-mode text or a key. A
    /// simulator in Normal mode takes the command the input's text names.
    ///
    /// # Errors
    ///
    /// Returns a [`SimulatorError`] if the input fails.
    pub fn execute_insert(
        &mut self,
        input: &crate::helix::InsertInput,
    ) -> Result<(), SimulatorError> {
        self.player_action(
            |mode| typed_keys_of(mode, input.command(), || input.clone()),
            |sim| commands::execute_insert_any_mode(sim, input),
        )
    }

    /// Whether `{count}mr{from}<to>` would find its pairs now; changes nothing
    ///
    /// # Errors
    ///
    /// The error the replace itself would return for those pairs.
    pub(crate) fn check_surround_pairs(
        &self,
        from: char,
        count: std::num::NonZeroUsize,
    ) -> Result<(), SimulatorError> {
        match self {
            Self::Normal(sim) => commands::editing::surround_pairs(sim, from, count).map(drop),
            Self::Insert(sim) => commands::editing::surround_pairs(sim, from, count).map(drop),
        }
    }

    /// Execute a parsed Normal-mode command, handling mode transitions.
    ///
    /// The typed counterpart of [`AnyModeSimulator::execute_command`]: a
    /// simulator that is in Insert mode takes the command as typed text.
    ///
    /// # Errors
    ///
    /// Returns a [`SimulatorError`] if the command fails.
    pub(crate) fn execute_normal(
        &mut self,
        command: &crate::helix::normal_command::NormalCommand,
    ) -> Result<(), SimulatorError> {
        self.player_action(
            |mode| match mode {
                Mode::Normal => command_macro_keys(command),
                Mode::Insert => InsertInput::from_command(command).keys(),
            },
            |sim| commands::execute_normal_any_mode(sim, command),
        )
    }

    /// Run one player action atomically, and append the keys that type it to
    /// the macro being recorded.
    ///
    /// The action that starts or stops a recording is not part of it. A failed
    /// action is recorded, as in `hx`, except one refused for size.
    fn player_action(
        &mut self,
        keys: impl FnOnce(Mode) -> Vec<KeyEvent>,
        run: impl FnOnce(&mut Self) -> Result<(), SimulatorError>,
    ) -> Result<(), SimulatorError> {
        let keys = self.is_recording_macro().then(|| keys(self.mode()));
        let result = self.atomically(run);
        if let Some(keys) = keys
            && !matches!(result, Err(SimulatorError::DocumentTooLarge { .. }))
        {
            self.macro_recorder_mut().record(keys);
        }
        result
    }

    fn macro_recorder_mut(&mut self) -> &mut MacroRecorder {
        match self {
            Self::Normal(sim) => &mut sim.macro_recorder,
            Self::Insert(sim) => &mut sim.macro_recorder,
        }
    }

    /// Run one player command so that a refusal for size or for the replay
    /// budget leaves no trace.
    ///
    /// A counted command or a macro replay makes several edits, and a cap
    /// may only be hit by a later one.
    fn atomically(
        &mut self,
        run: impl FnOnce(&mut Self) -> Result<(), SimulatorError>,
    ) -> Result<(), SimulatorError> {
        let checkpoint = self.clone();
        let result = run(self);
        if matches!(
            result,
            Err(SimulatorError::DocumentTooLarge { .. }
                | SimulatorError::ReplayBudgetExceeded { .. })
        ) {
            *self = checkpoint;
        }
        result
    }

    /// Execute `base` with a count prefix, as `{count}{base}` would.
    ///
    /// The single counted-execution mechanism: the command's
    /// [`CountBehavior`](crate::helix::registry::CountBehavior) decides
    /// whether it repeats, runs once, or receives the count (`2G`, `3fa`).
    ///
    /// # Errors
    ///
    /// Returns a [`SimulatorError`] if the command fails or does not exist.
    #[cfg(test)]
    pub(crate) fn execute_counted(
        &mut self,
        base: &str,
        count: std::num::NonZeroUsize,
    ) -> Result<(), SimulatorError> {
        commands::execute_command_any_mode(self, &format!("{count}{base}"))
    }

    /// Get reference to repeat buffer
    pub fn repeat_buffer(&self) -> &RepeatBuffer {
        match self {
            Self::Normal(sim) => sim.repeat_buffer(),
            Self::Insert(sim) => sim.repeat_buffer(),
        }
    }

    /// Create an `EditorSnapshot` from current simulator state.
    ///
    /// This is the preferred way to capture simulator state for:
    /// - Comparison with target state
    /// - Serialization/persistence
    /// - Test assertions
    pub fn to_snapshot(&self) -> EditorSnapshot {
        match self {
            Self::Normal(sim) => sim.to_snapshot(),
            Self::Insert(sim) => sim.to_snapshot(),
        }
    }

    /// Check if simulator state matches a target snapshot.
    ///
    /// Used for completion checking. Performs order-independent
    /// selection comparison for multi-cursor scenarios. In addition to
    /// content/cursor/selection equality, the editor must be back in
    /// Normal mode: a scenario is only "complete" once the documented
    /// solution has fully run, and every scenario solution that enters
    /// Insert mode returns to Normal mode (via `Escape`) before the
    /// target state is reached. Without this check, a scenario whose
    /// target content is reachable mid-Insert (e.g. `o` immediately
    /// after opening a blank line) would register as complete before
    /// the trailing `Escape` is pressed.
    pub fn matches_snapshot(&self, target: &EditorSnapshot) -> bool {
        self.mode() == Mode::Normal
            && match self {
                Self::Normal(sim) => sim.matches_snapshot(target),
                // Unreachable: the `mode() == Mode::Normal` check above
                // already short-circuits before this arm can run.
                Self::Insert(_) => false,
            }
    }

    /// Create from an `EditorSnapshot` in Normal mode.
    pub fn from_snapshot(snapshot: &EditorSnapshot) -> Self {
        Self::Normal(HelixSimulator::from_snapshot(snapshot))
    }

    /// Get display facade for UI rendering.
    ///
    /// The display facade provides row/col conversion from char offsets
    /// without copying data. Use this at the UI boundary for rendering.
    pub fn display(&self) -> EditorDisplay<'_> {
        match self {
            Self::Normal(sim) => sim.display(),
            Self::Insert(sim) => sim.display(),
        }
    }
}

// Repeat command implementation for AnyModeSimulator
impl AnyModeSimulator {
    /// Execute the repeat (`.`) command
    ///
    /// Replays the last recorded action. If no action has been recorded,
    /// this is a no-op. The repeat command itself is never recorded.
    pub(super) fn execute_repeat(&mut self) -> Result<(), SimulatorError> {
        self.execute_repeat_impl()
    }

    /// Execute repeat (internal implementation with depth/state tracking)
    fn execute_repeat_impl(&mut self) -> Result<(), SimulatorError> {
        let session = match self {
            Self::Normal(sim) => {
                // Check recursion depth
                if sim.repeat_depth >= MAX_REPEAT_DEPTH {
                    return Ok(());
                }
                sim.repeat_buffer.last_insert().cloned()
            }
            Self::Insert(_) => return Ok(()), // Can't repeat in insert mode
        };

        let Some(session) = session else {
            return Ok(());
        };

        // Set repeating flag and increment depth, capturing the prior value
        // of `is_repeating` so it can be restored (not just cleared) below.
        // Only reachable here from the Normal arm - Insert already returned
        // above.
        let prior_is_repeating = match self {
            Self::Normal(sim) => {
                let prior = sim.is_repeating;
                sim.is_repeating = true;
                sim.repeat_depth += 1;
                prior
            }
            Self::Insert(_) => unreachable!("Insert mode returns Ok(()) above"),
        };

        let result = replay_insert_session(self, &session);

        // Restore the repeating flag and depth unconditionally, on whichever
        // mode replay ended in - unlike `.`, a macro replay containing an
        // insert excursion with no trailing Escape can end in Insert mode.
        // Restoring (not clearing) `is_repeating` matters for nested replay:
        // clearing it would drop the outer replay's flag. `saturating_sub`
        // also avoids a debug-build underflow panic if depth is ever 0 here.
        match self {
            Self::Normal(sim) => {
                sim.is_repeating = prior_is_repeating;
                sim.repeat_depth = sim.repeat_depth.saturating_sub(1);
            }
            Self::Insert(sim) => {
                sim.is_repeating = prior_is_repeating;
                sim.repeat_depth = sim.repeat_depth.saturating_sub(1);
            }
        }

        result
    }
}

/// What a macro records for `command`: nothing for `Q` and `q` themselves.
fn command_macro_keys(command: &NormalCommand) -> Vec<KeyEvent> {
    match command {
        NormalCommand::Macro(_) => Vec::new(),
        other => other.keys(),
    }
}

/// [`command_macro_keys`] for a command string, which is typed text in Insert mode.
fn typed_keys_of(mode: Mode, cmd: &str, insert: impl FnOnce() -> InsertInput) -> Vec<KeyEvent> {
    match mode {
        Mode::Normal => NormalCommand::parse(cmd)
            .map_or_else(|_| Vec::new(), |command| command_macro_keys(&command)),
        Mode::Insert => insert().keys(),
    }
}

/// Replay one recorded Insert session through the live dispatch path:
/// entry command, typed text interleaved with its non-text keys, `Escape`.
fn replay_insert_session(
    sim: &mut AnyModeSimulator,
    session: &RecordedInsert,
) -> Result<(), SimulatorError> {
    let entry = session.entry.unwrap_or(InsertEntryCommand::Insert);
    commands::execute_normal_any_mode(sim, &NormalCommand::InsertEntry(entry))?;

    let mut pending_keys = session.keys.iter().peekable();
    for (typed, ch) in session.text.chars().enumerate() {
        while let Some(key) = pending_keys.next_if(|k| k.after_chars <= typed) {
            commands::execute_insert_any_mode(sim, &InsertInput::Key(key.action))?;
        }
        commands::execute_insert_any_mode(sim, &InsertInput::Text(ch.to_string()))?;
    }
    for key in pending_keys {
        commands::execute_insert_any_mode(sim, &InsertInput::Key(key.action))?;
    }

    commands::execute_insert_any_mode(sim, &InsertInput::Escape)
}
