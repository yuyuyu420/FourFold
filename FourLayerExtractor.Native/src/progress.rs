use crate::model::{Emit, Event, WorkProgress};
use std::sync::{atomic::{AtomicU64, Ordering}, Arc, Mutex};
use std::time::{Duration, Instant};

static NEXT_OPERATION: AtomicU64 = AtomicU64::new(1);
const INTERVAL: Duration = Duration::from_millis(180);

pub(crate) fn scoped(emit: &Emit, index: usize, layer: Option<usize>) -> Emit {
    let emit = emit.clone();
    Arc::new(move |event| match event {
        Event::WorkProgress(mut progress) => {
            progress.index = index;
            progress.layer = layer.or(progress.layer);
            emit(Event::WorkProgress(progress));
        }
        other => emit(other),
    })
}

struct State {
    progress: WorkProgress,
    started: Instant,
    reported: Instant,
}

pub(crate) struct Reporter {
    emit: Emit,
    state: Mutex<State>,
}

impl Reporter {
    pub(crate) fn new(emit: &Emit, phase: &'static str, unit: &'static str, total: Option<u64>) -> Arc<Self> {
        let now = Instant::now();
        let reporter = Arc::new(Self {
            emit: emit.clone(),
            state: Mutex::new(State {
                progress: WorkProgress {
                    index: 0, layer: None,
                    operation: NEXT_OPERATION.fetch_add(1, Ordering::Relaxed),
                    phase, unit, completed: 0, total,
                    read_bytes: None, written_bytes: None,
                    elapsed_ms: 0, finished: false,
                },
                started: now, reported: now,
            }),
        });
        reporter.flush();
        reporter
    }

    fn change(&self, force: bool, change: impl FnOnce(&mut WorkProgress)) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        change(&mut state.progress);
        if let Some(total) = state.progress.total {
            state.progress.completed = state.progress.completed.min(total);
        }
        state.progress.elapsed_ms = state.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        if !force && state.reported.elapsed() < INTERVAL { return; }
        state.reported = Instant::now();
        // Keep delivery ordered even when IO availability changes within one millisecond.
        (self.emit)(Event::WorkProgress(state.progress.clone()));
    }

    pub(crate) fn advance(&self, delta: u64) {
        self.change(false, |progress| progress.completed = progress.completed.saturating_add(delta));
    }

    pub(crate) fn bytes(&self, completed: u64) {
        self.change(false, |progress| {
            progress.completed = progress.completed.max(completed);
            progress.read_bytes = Some(completed);
            progress.written_bytes = Some(completed);
        });
    }

    pub(crate) fn percent(&self, percent: u64) {
        self.change(false, |progress| progress.completed = progress.completed.max(percent.min(100)));
    }

    pub(crate) fn io(&self, counters: Option<(u64, u64)>) {
        self.change(false, |progress| {
            if let Some((read, written)) = counters {
                progress.read_bytes = Some(progress.read_bytes.unwrap_or(0).max(read));
                progress.written_bytes = Some(progress.written_bytes.unwrap_or(0).max(written));
            } else {
                progress.read_bytes = None;
                progress.written_bytes = None;
            }
        });
    }

    pub(crate) fn flush(&self) { self.change(true, |_| {}); }

    pub(crate) fn finish(&self) {
        self.change(true, |progress| {
            if let Some(total) = progress.total { progress.completed = total; }
            progress.finished = true;
        });
    }
}

pub(crate) fn percent_frame(bytes: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(bytes).ok()?.trim_start();
    let count = text.bytes().take_while(u8::is_ascii_digit).count();
    if count == 0 || count > 3 || text.as_bytes().get(count) != Some(&b'%') { return None; }
    if text.as_bytes().get(count + 1).is_some_and(|byte| !byte.is_ascii_whitespace()) { return None; }
    text[..count].parse::<u64>().ok().filter(|value| *value <= 100)
}

#[derive(Default)]
pub(crate) struct ConsoleFrames { pending: Vec<u8> }
impl ConsoleFrames {
    pub(crate) fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        for &byte in bytes {
            if matches!(byte, b'\r' | b'\n' | 8) {
                if !self.pending.is_empty() { frames.push(std::mem::take(&mut self.pending)); }
            } else {
                self.pending.push(byte);
                if self.pending.len() == 16384 { frames.push(std::mem::take(&mut self.pending)); }
            }
        }
        frames
    }
    pub(crate) fn finish(&mut self) -> Option<Vec<u8>> {
        (!self.pending.is_empty()).then(|| std::mem::take(&mut self.pending))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_console_percentages_preserve_unicode_errors_and_ignore_filenames() {
        let data = "  7% 3 - 文件.bin\r\u{8}\u{8} 42%\r100%\nERROR: wrong password 😀\n- 50%.txt\n101%\n7%file".as_bytes();
        let mut parser = ConsoleFrames::default();
        let mut frames = Vec::new();
        for chunk in data.chunks(3) { frames.extend(parser.push(chunk)); }
        frames.extend(parser.finish());
        let values: Vec<_> = frames.iter().filter_map(|frame| percent_frame(frame)).collect();
        assert_eq!(values, vec![7, 42, 100]);
        assert!(frames.iter().any(|frame| frame == "ERROR: wrong password 😀".as_bytes()));
        assert!(frames.iter().any(|frame| frame == b"- 50%.txt"));
    }

    #[test]
    fn operations_are_scoped_throttled_and_finish_only_when_requested() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let emit: Emit = Arc::new(move |event| if let Event::WorkProgress(progress) = event {
            captured.lock().unwrap().push(progress);
        });
        let scoped = scoped(&emit, 4, Some(7));
        let first = Reporter::new(&scoped, "decrypt", "bytes", Some(1024));
        for _ in 0..100 { first.advance(1); }
        first.flush();
        let retry = Reporter::new(&scoped, "extract", "percent", Some(100));
        retry.percent(75);
        retry.percent(20);
        retry.io(Some((4096, 8192)));
        retry.finish();
        let events = events.lock().unwrap();
        assert!(events.len() < 12);
        assert!(events.iter().all(|progress| progress.index == 4 && progress.layer == Some(7)));
        assert!(events.iter().filter(|p| p.operation == events[0].operation).all(|p| !p.finished));
        assert!(events.iter().any(|p| p.phase == "decrypt" && p.completed == 100));
        assert!(events.iter().any(|p| p.phase == "extract" && p.completed == 0 && !p.finished));
        let final_event = events.last().unwrap();
        assert!(final_event.operation > events[0].operation);
        assert_eq!(final_event.completed, 100);
        assert_eq!(final_event.written_bytes, Some(8192));
        assert!(final_event.finished);
    }

    #[test]
    fn io_availability_and_finished_snapshots_keep_emission_order() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let emit: Emit = Arc::new(move |event| if let Event::WorkProgress(progress) = event {
            captured.lock().unwrap().push(progress);
        });
        let reporter = Reporter::new(&emit, "extract", "percent", Some(100));
        reporter.io(Some((4096, 8192)));
        reporter.flush();
        reporter.io(None);
        reporter.flush();
        reporter.io(Some((8192, 16384)));
        reporter.finish();
        let events = events.lock().unwrap();
        let states: Vec<_> = events.iter().map(|p| (p.read_bytes, p.written_bytes, p.finished)).collect();
        let known = states.iter().position(|p| *p == (Some(4096), Some(8192), false)).unwrap();
        let unavailable = states.iter().enumerate().skip(known + 1)
            .find(|(_, p)| **p == (None, None, false)).unwrap().0;
        assert!(unavailable > known);
        assert_eq!(states.last().unwrap(), &(Some(8192), Some(16384), true));
        assert_eq!(events.last().unwrap().completed, 100);
    }

    #[test]
    fn unknown_totals_stay_unknown_and_large_console_lines_are_bounded() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let emit: Emit = Arc::new(move |event| if let Event::WorkProgress(progress) = event {
            captured.lock().unwrap().push(progress);
        });
        let reporter = Reporter::new(&emit, "scan", "items", None);
        reporter.advance(15330);
        reporter.finish();
        let events = events.lock().unwrap();
        assert_eq!(events.last().unwrap().total, None);
        assert_eq!(events.last().unwrap().completed, 15330);
        let mut parser = ConsoleFrames::default();
        let frames = parser.push(&vec![b'x'; 100000]);
        assert!(frames.iter().all(|frame| frame.len() <= 16384));
        assert!(parser.finish().unwrap().len() < 16384);
    }
}
