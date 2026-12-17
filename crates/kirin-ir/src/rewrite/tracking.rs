//! Mutation history is optional. The edit bit belongs to the rewriter, so a
//! listener can filter or discard events without hiding an edit.

use super::MutationEvent;

/// A statically selected destination for [`Rewriter`](crate::Rewriter) events.
///
/// A closure taking a [`MutationEvent`] is a sink. It sees events in log order,
/// including erasures during normal drop. Events may describe intermediate
/// states of a single edit. A sink must not panic. As with a panicking dialect,
/// a panic can leave the borrowed stage incomplete.
pub trait MutationSink {
    /// Set to false to skip the event stream, including the work to group
    /// repeated operand changes by statement.
    const RECORD_EVENTS: bool = true;

    fn record(&mut self, event: MutationEvent);
}

impl<F: FnMut(MutationEvent)> MutationSink for F {
    fn record(&mut self, event: MutationEvent) {
        self(event);
    }
}

/// The append-only event log used by [`Rewriter::new`](crate::Rewriter::new).
pub struct MutationLog(pub(super) Vec<MutationEvent>);

impl MutationSink for MutationLog {
    #[inline]
    fn record(&mut self, event: MutationEvent) {
        self.0.push(event);
    }
}

/// Keep only the rewriter's edit bit. See [`Rewriter::without_events`](crate::Rewriter::without_events).
pub struct NoEvents;

impl MutationSink for NoEvents {
    const RECORD_EVENTS: bool = false;

    fn record(&mut self, _: MutationEvent) {}
}
