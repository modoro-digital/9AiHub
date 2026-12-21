//! Incremental Server-Sent Events parser.
//!
//! Linear time: every input byte is scanned for a line terminator once
//! (`scan` remembers where the last search stopped), complete lines are
//! consumed by moving a read offset, and the buffer is compacted only when the
//! consumed part is at least as large as the rest, so the copying is amortised
//! O(1) per byte.
//!
//! Bounded memory: a single line, or the `data` of a single event, may not
//! exceed [`MAX_SSE_EVENT_BYTES`] (16 MiB). Past that the event is dropped,
//! the parser skips to the next event boundary and records an error that the
//! caller collects with [`SseParser::take_error`].

/// Largest line, and largest accumulated `data` of one event, in bytes.
pub const MAX_SSE_EVENT_BYTES: usize = 16 << 20;

/// One parsed Server-Sent Event.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// Incremental SSE parser: feed arbitrary byte chunks, get complete events.
///
/// Handles `\n`, `\r\n` and lone `\r` terminators (also when `\r` and `\n`
/// arrive in different chunks), comments, and UTF-8 sequences split across
/// chunks (lines are decoded only once complete).
///
/// Oversized input: when a line or an event's data exceeds the limit
/// ([`MAX_SSE_EVENT_BYTES`] by default), that event is dropped and
/// [`SseParser::take_error`] returns a message. Callers should check it after
/// every [`push`](SseParser::push)/[`finish`](SseParser::finish) and treat
/// it as an upstream error (the response is broken; end the stream with an
/// error rather than forwarding a truncated event).
#[derive(Debug)]
pub struct SseParser {
    buf: Vec<u8>,
    /// Read offset: bytes before it were consumed.
    start: usize,
    /// Bytes before it (and at or after `start`) contain no terminator,
    /// except possibly a trailing `\r` waiting for its `\n`.
    scan: usize,
    event: Option<String>,
    data: Vec<String>,
    data_bytes: usize,
    has_data: bool,
    limit: usize,
    /// Dropping the rest of an oversized line (up to its terminator).
    discard_line: bool,
    /// Ignoring field lines until the next blank line (event was dropped).
    skip_event: bool,
    error: Option<String>,
}

impl Default for SseParser {
    fn default() -> Self {
        Self::with_limit(MAX_SSE_EVENT_BYTES)
    }
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// A parser with a custom per-line / per-event limit in bytes.
    pub fn with_limit(limit: usize) -> Self {
        Self {
            buf: Vec::new(),
            start: 0,
            scan: 0,
            event: None,
            data: Vec::new(),
            data_bytes: 0,
            has_data: false,
            limit: limit.max(1),
            discard_line: false,
            skip_event: false,
            error: None,
        }
    }

    /// The first oversize error since the last call, if any. The server
    /// should treat it as an upstream error.
    pub fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }

    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.compact();
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some((from, to, next)) = self.next_line() {
            self.start = next;
            self.scan = next;
            if self.discard_line {
                self.discard_line = false;
                continue;
            }
            if to - from > self.limit {
                self.overflow("line");
                continue;
            }
            let line = String::from_utf8_lossy(&self.buf[from..to]).into_owned();
            self.handle_line(&line, &mut out);
        }
        let pending = self.buf.len() - self.start;
        if self.discard_line {
            // Still inside the oversized line: drop what we have.
            self.drop_pending();
        } else if pending > self.limit {
            self.overflow("line");
            self.discard_line = true;
            self.drop_pending();
        }
        out
    }

    /// Flush at end of input: processes a trailing unterminated line and
    /// dispatches a pending event that was not followed by a blank line.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        let mut rest = &self.buf[self.start..];
        if rest.last() == Some(&b'\r') {
            rest = &rest[..rest.len() - 1];
        }
        if !rest.is_empty() && !self.discard_line {
            let line = String::from_utf8_lossy(rest).into_owned();
            self.handle_line(&line, &mut out);
        }
        self.buf.clear();
        self.start = 0;
        self.scan = 0;
        self.discard_line = false;
        self.handle_line("", &mut out);
        out
    }

    /// Find the next complete line, scanning only bytes not scanned before:
    /// `(from, to, next)` where the line is `buf[from..to]` and its
    /// terminator ends at `next`. `None` when no complete line is buffered.
    fn next_line(&self) -> Option<(usize, usize, usize)> {
        let from = self.start;
        let scan_from = self.scan.max(from);
        let rel = self.buf[scan_from..]
            .iter()
            .position(|&b| b == b'\n' || b == b'\r')?;
        let pos = scan_from + rel;
        let next = if self.buf[pos] == b'\r' {
            match self.buf.get(pos + 1) {
                Some(b'\n') => pos + 2,
                Some(_) => pos + 1,
                // The matching `\n` may arrive in the next chunk.
                None => return None,
            }
        } else {
            pos + 1
        };
        Some((from, pos, next))
    }

    /// Remember how far we scanned, then drop consumed bytes when they make
    /// up at least half of the buffer (amortised O(1) per byte).
    fn compact(&mut self) {
        // After `next_line` returned None everything up to the end was scanned, except
        // a trailing `\r` that must be looked at again with the next byte.
        let mut scanned = self.buf.len();
        if self.buf.last() == Some(&b'\r') {
            scanned -= 1;
        }
        self.scan = scanned.max(self.start);
        if self.start > 0 && self.start >= self.buf.len() - self.start {
            self.buf.drain(..self.start);
            self.scan -= self.start;
            self.start = 0;
        }
    }

    fn drop_pending(&mut self) {
        // Keep a trailing `\r`: with the next byte it may end the line.
        let keep_cr = self.buf.last() == Some(&b'\r');
        self.buf.clear();
        self.start = 0;
        self.scan = 0;
        if keep_cr {
            self.buf.push(b'\r');
        }
    }

    fn overflow(&mut self, what: &str) {
        if self.error.is_none() {
            self.error = Some(format!(
                "upstream SSE {what} exceeds {} bytes; event dropped",
                self.limit
            ));
        }
        self.reset_event();
        self.skip_event = true;
    }

    fn reset_event(&mut self) {
        self.event = None;
        self.data.clear();
        self.data_bytes = 0;
        self.has_data = false;
    }

    fn handle_line(&mut self, line: &str, out: &mut Vec<SseEvent>) {
        if line.is_empty() {
            if self.has_data && !self.skip_event {
                out.push(SseEvent {
                    event: self.event.take(),
                    data: std::mem::take(&mut self.data).join("\n"),
                });
            }
            self.reset_event();
            self.skip_event = false;
            return;
        }
        if self.skip_event || line.starts_with(':') {
            return;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => {
                self.data_bytes += value.len() + 1;
                if self.data_bytes > self.limit {
                    self.overflow("event");
                    return;
                }
                self.data.push(value.to_string());
                self.has_data = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_bytewise(p: &mut SseParser, s: &[u8]) -> Vec<SseEvent> {
        let mut out = Vec::new();
        for b in s {
            out.extend(p.push(std::slice::from_ref(b)));
        }
        out
    }

    #[test]
    fn bytewise_matches_whole() {
        let s = b"event: a\r\ndata: 1\r\n\r\n: c\rdata: 2\r\rdata: x\ndata: y\n\n";
        let mut whole = SseParser::new();
        let mut a = whole.push(s);
        a.extend(whole.finish());
        let mut p = SseParser::new();
        let mut b = feed_bytewise(&mut p, s);
        b.extend(p.finish());
        assert_eq!(a, b);
        assert_eq!(a.len(), 3);
        assert_eq!(a[2].data, "x\ny");
    }

    #[test]
    fn oversized_line_dropped_and_parsing_resumes() {
        let mut p = SseParser::with_limit(16);
        let mut out = p.push(b"data: ok\n\nevent: big\ndata: ");
        out.extend(p.push(&[b'x'; 40]));
        assert_eq!(
            p.take_error().as_deref().map(|e| e.contains("line")),
            Some(true)
        );
        assert!(p.take_error().is_none());
        out.extend(p.push(b"xxxx\r"));
        out.extend(p.push(b"\ndata: more of big\n\ndata: next\n\n"));
        out.extend(p.finish());
        let data: Vec<_> = out.iter().map(|e| e.data.as_str()).collect();
        assert_eq!(data, ["ok", "next"]);
        assert!(out[1].event.is_none());
        assert!(p.buf.len() < 64);
    }

    #[test]
    fn oversized_complete_line_in_one_chunk() {
        let mut p = SseParser::with_limit(8);
        let out = p.push(b"data: 0123456789abcdef\n\ndata: a\n\n");
        assert_eq!(
            out,
            vec![SseEvent {
                event: None,
                data: "a".into()
            }]
        );
        assert!(p.take_error().is_some());
    }

    #[test]
    fn oversized_event_from_many_lines() {
        let mut p = SseParser::with_limit(10);
        let out = p.push(b"data: 1234\ndata: 5678\ndata: 9\n\ndata: z\n\n");
        assert_eq!(
            out,
            vec![SseEvent {
                event: None,
                data: "z".into()
            }]
        );
        assert!(p.take_error().unwrap().contains("event"));
    }

    #[test]
    fn buffer_is_compacted() {
        let mut p = SseParser::new();
        for _ in 0..10_000 {
            assert_eq!(p.push(b"data: 0123456789\n\n").len(), 1);
        }
        assert!(p.buf.len() < 64, "{}", p.buf.len());
    }
}
