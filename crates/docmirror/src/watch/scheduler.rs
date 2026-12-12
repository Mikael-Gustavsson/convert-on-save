//! När nästa pass ska köras (WP11): en ren tillståndsmaskin utan I/O, så att
//! sammanslagning, debounce och schemat kan testas med konstruerade tidpunkter.
//!
//! - Polltiduret räknas från förra passets **slut**, så passen överlappar aldrig och
//!   ett långsamt träd får automatiskt glesare pass.
//! - En filhändelse ger ett pass `debounce` efter den senaste händelsen, men högst
//!   [`MAX_BATCH_FACTOR`] × `debounce` efter den första (en fil som skrivs hela tiden
//!   skjuter inte upp passet för evigt).
//! - Under ett pass slås alla utlösare ihop till **högst ett** väntande pass. En full
//!   avstämning går före ett vanligt pass.
//! - Uppskjutna filer (settle) ger ett pass när den första blir gammal nog.
//! - `IN_Q_OVERFLOW` ger ett pass direkt.

use std::time::{Duration, Instant};

/// Sorts pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PassKind {
    /// Inkrementellt pass (storlek + mtime, SHA-256 vid avvikelse).
    Incremental,
    /// Full avstämning: SHA-256 för alla filer.
    Full,
}

impl PassKind {
    /// Namnet i loggen och statusfilen.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Incremental => "incremental",
            Self::Full => "full",
        }
    }
}

/// Varför ett pass startade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// Första passet efter start.
    Start,
    /// Polltiduret.
    Poll,
    /// Filhändelser (inotify).
    Event,
    /// Uppskjutna filer är gamla nog.
    Deferred,
    /// Kööverflöd i inotify.
    Overflow,
    /// Schemalagd full avstämning.
    Full,
    /// Utlöst medan ett pass körde.
    Coalesced,
}

impl Trigger {
    /// Namnet i loggen och statusfilen.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Poll => "poll",
            Self::Event => "event",
            Self::Deferred => "deferred",
            Self::Overflow => "overflow",
            Self::Full => "full_reconcile",
            Self::Coalesced => "coalesced",
        }
    }
}

/// Längsta väntan från första händelsen, i antal `debounce`.
pub const MAX_BATCH_FACTOR: u32 = 5;

/// Ett väntande pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pending {
    kind: PassKind,
    trigger: Trigger,
}

/// Schemaläggaren.
#[derive(Debug, Clone)]
pub struct Scheduler {
    poll_interval: Duration,
    debounce: Duration,
    running: bool,
    /// Ett pass som ska köras så snart som möjligt (inget pass kör).
    due_now: Option<Pending>,
    /// Utlöst under ett pass: körs direkt efter.
    after_run: Option<Pending>,
    next_poll: Instant,
    next_full: Option<Instant>,
    deferred_at: Option<Instant>,
    /// Första och senaste händelsen sedan förra passet.
    events: Option<(Instant, Instant)>,
}

impl Scheduler {
    /// En ny schemaläggare; första passet är inkrementellt och körs direkt.
    pub fn new(now: Instant, poll_interval: Duration, debounce: Duration) -> Self {
        Self {
            poll_interval,
            debounce,
            running: false,
            due_now: Some(Pending {
                kind: PassKind::Incremental,
                trigger: Trigger::Start,
            }),
            after_run: None,
            next_poll: now + poll_interval,
            next_full: None,
            deferred_at: None,
            events: None,
        }
    }

    /// Sätter tidpunkten för nästa fulla avstämning (`None` = ingen).
    pub fn set_next_full(&mut self, at: Option<Instant>) {
        self.next_full = at;
    }

    /// Nästa fulla avstämning.
    pub fn next_full(&self) -> Option<Instant> {
        self.next_full
    }

    /// Om ett pass kör.
    pub fn is_running(&self) -> bool {
        self.running
    }

    fn request(&mut self, kind: PassKind, trigger: Trigger) {
        let p = Pending { kind, trigger };
        let slot = if self.running {
            &mut self.after_run
        } else {
            &mut self.due_now
        };
        *slot = Some(match *slot {
            Some(cur) if cur.kind >= kind => cur,
            _ => p,
        });
    }

    /// En filhändelse.
    pub fn on_event(&mut self, now: Instant) {
        if self.running {
            // Passet kan ha missat ändringen: ett nytt pass efter debounce.
            self.events = Some((now, now));
            return;
        }
        self.events = Some(match self.events {
            Some((first, _)) => (first, now),
            None => (now, now),
        });
    }

    /// Kööverflöd: händelser har tappats, ett pass behövs direkt.
    pub fn on_overflow(&mut self) {
        self.request(PassKind::Incremental, Trigger::Overflow);
    }

    fn event_deadline(&self) -> Option<Instant> {
        self.events.map(|(first, last)| {
            (last + self.debounce).min(first + self.debounce * MAX_BATCH_FACTOR)
        })
    }

    /// Nästa tidpunkt då något ska hända (passet kan vara försenat av ett pågående).
    pub fn next_wakeup(&self) -> Instant {
        let mut t = self.next_poll;
        for c in [self.next_full, self.deferred_at, self.event_deadline()]
            .into_iter()
            .flatten()
        {
            t = t.min(c);
        }
        t
    }

    /// Om ett pass ska starta nu: markerar det som pågående och ger sort och orsak.
    pub fn take_due(&mut self, now: Instant) -> Option<(PassKind, Trigger)> {
        if self.running {
            return None;
        }
        if self.next_full.is_some_and(|t| t <= now) {
            self.next_full = None;
            self.request(PassKind::Full, Trigger::Full);
        }
        if self.event_deadline().is_some_and(|t| t <= now) {
            self.request(PassKind::Incremental, Trigger::Event);
        }
        if self.deferred_at.is_some_and(|t| t <= now) {
            self.request(PassKind::Incremental, Trigger::Deferred);
        }
        if self.next_poll <= now {
            self.request(PassKind::Incremental, Trigger::Poll);
        }
        let p = self.due_now.take()?;
        self.running = true;
        self.events = None;
        self.deferred_at = None;
        Some((p.kind, p.trigger))
    }

    /// Passet är klart. `deferred_retry` är tiden tills den första uppskjutna filen är
    /// gammal nog (en liten marginal läggs till).
    pub fn pass_finished(&mut self, now: Instant, deferred_retry: Option<Duration>) {
        self.running = false;
        self.next_poll = now + self.poll_interval;
        self.deferred_at = deferred_retry.map(|d| now + d + Duration::from_millis(250));
        if let Some(p) = self.after_run.take() {
            self.due_now = Some(Pending {
                kind: p.kind,
                trigger: Trigger::Coalesced,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    fn sched(t0: Instant) -> Scheduler {
        Scheduler::new(t0, 60 * S, 2 * S)
    }

    #[test]
    fn wp11_first_pass_immediately_then_poll() {
        let t0 = Instant::now();
        let mut s = sched(t0);
        assert_eq!(
            s.take_due(t0),
            Some((PassKind::Incremental, Trigger::Start))
        );
        assert_eq!(s.take_due(t0), None, "running");
        s.pass_finished(t0 + 5 * S, None);
        assert_eq!(s.next_wakeup(), t0 + 65 * S, "poll counted from pass end");
        assert_eq!(s.take_due(t0 + 64 * S), None);
        assert_eq!(
            s.take_due(t0 + 65 * S),
            Some((PassKind::Incremental, Trigger::Poll))
        );
    }

    #[test]
    fn wp11_events_are_debounced_and_capped() {
        let t0 = Instant::now();
        let mut s = sched(t0);
        s.take_due(t0);
        s.pass_finished(t0, None);
        s.on_event(t0 + S);
        s.on_event(t0 + 2 * S);
        assert_eq!(s.next_wakeup(), t0 + 4 * S);
        assert_eq!(s.take_due(t0 + 3 * S), None);
        // Händelser hela tiden: högst 5 × debounce från den första.
        for i in 3..20 {
            s.on_event(t0 + i * S);
        }
        assert_eq!(s.next_wakeup(), t0 + 11 * S);
        assert_eq!(
            s.take_due(t0 + 11 * S),
            Some((PassKind::Incremental, Trigger::Event))
        );
    }

    #[test]
    fn wp11_triggers_coalesce_while_running() {
        let t0 = Instant::now();
        let mut s = sched(t0);
        s.take_due(t0);
        // Många utlösare under passet.
        s.on_event(t0 + S);
        s.on_overflow();
        s.on_event(t0 + 2 * S);
        s.on_overflow();
        assert_eq!(s.take_due(t0 + 3 * S), None);
        s.pass_finished(t0 + 100 * S, None);
        // Exakt ett väntande pass, direkt efter.
        assert_eq!(
            s.take_due(t0 + 100 * S),
            Some((PassKind::Incremental, Trigger::Coalesced))
        );
        s.pass_finished(t0 + 101 * S, None);
        // Händelsen under passet gav ingen extra körning utöver den sammanslagna.
        assert_eq!(s.take_due(t0 + 102 * S), None);
        assert_eq!(s.next_wakeup(), t0 + 161 * S);
    }

    #[test]
    fn wp11_event_during_pass_runs_after_debounce() {
        let t0 = Instant::now();
        let mut s = sched(t0);
        s.take_due(t0);
        s.on_event(t0 + S);
        s.pass_finished(t0 + 10 * S, None);
        assert_eq!(s.next_wakeup(), t0 + 3 * S, "deadline already passed");
        assert_eq!(
            s.take_due(t0 + 10 * S),
            Some((PassKind::Incremental, Trigger::Event))
        );
    }

    #[test]
    fn wp11_full_reconcile_wins_and_is_coalesced() {
        let t0 = Instant::now();
        let mut s = sched(t0);
        s.set_next_full(Some(t0 + 30 * S));
        s.take_due(t0);
        s.pass_finished(t0 + S, None);
        assert_eq!(s.next_wakeup(), t0 + 30 * S);
        s.on_event(t0 + 29 * S);
        assert_eq!(
            s.take_due(t0 + 31 * S),
            Some((PassKind::Full, Trigger::Full))
        );
        assert_eq!(s.next_full(), None, "caller sets the next one");
        // Full begärd under ett pass går före ett vanligt.
        s.on_overflow();
        s.set_next_full(Some(t0 + 32 * S));
        s.pass_finished(t0 + 40 * S, None);
        assert_eq!(
            s.take_due(t0 + 40 * S),
            Some((PassKind::Full, Trigger::Full))
        );
    }

    #[test]
    fn wp11_full_requested_while_running_is_kept() {
        let t0 = Instant::now();
        let mut s = sched(t0);
        s.take_due(t0);
        s.on_overflow();
        s.request(PassKind::Full, Trigger::Full);
        s.on_overflow();
        s.pass_finished(t0 + S, None);
        assert_eq!(
            s.take_due(t0 + S),
            Some((PassKind::Full, Trigger::Coalesced))
        );
    }

    #[test]
    fn wp11_deferred_files_get_a_pass() {
        let t0 = Instant::now();
        let mut s = sched(t0);
        s.take_due(t0);
        s.pass_finished(t0, Some(7 * S));
        let at = t0 + 7 * S + Duration::from_millis(250);
        assert_eq!(s.next_wakeup(), at);
        assert_eq!(s.take_due(at - Duration::from_millis(1)), None);
        assert_eq!(
            s.take_due(at),
            Some((PassKind::Incremental, Trigger::Deferred))
        );
        s.pass_finished(at, None);
        assert_eq!(s.next_wakeup(), at + 60 * S);
    }
}
