//! SseParser: linear time and bounded memory (QA Q6 / security S3).

use std::time::Instant;

use hub_translate::{SseEvent, SseParser, MAX_SSE_EVENT_BYTES};

fn push_chunked(p: &mut SseParser, bytes: &[u8], chunk: usize) -> Vec<SseEvent> {
    let mut out = Vec::new();
    for c in bytes.chunks(chunk) {
        out.extend(p.push(c));
    }
    out
}

/// Byte-at-a-time feeding of a long line was quadratic (each push rescanned
/// the whole buffer). 512 KiB one byte at a time must stay fast even in debug.
#[test]
fn bytewise_long_line_is_linear() {
    let mut line = b"data: ".to_vec();
    line.extend(std::iter::repeat_n(b'x', 512 * 1024));
    line.extend(b"\n\n");
    let t = Instant::now();
    let mut p = SseParser::new();
    let out = push_chunked(&mut p, &line, 1);
    let ms = t.elapsed().as_millis();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].data.len(), 512 * 1024);
    assert!(p.take_error().is_none());
    assert!(ms < 5_000, "{ms} ms");
}

#[test]
fn line_over_the_cap_is_dropped_with_error_and_memory_stays_bounded() {
    let mut p = SseParser::new();
    let mut out = p.push(b"data: before\n\ndata: ");
    let chunk = vec![b'y'; 1 << 20];
    for _ in 0..40 {
        out.extend(p.push(&chunk));
    }
    let err = p.take_error().expect("overflow reported");
    assert!(err.contains("exceeds"), "{err}");
    out.extend(p.push(b"\ndata: still same event\n\nevent: e\ndata: after\n\n"));
    out.extend(p.finish());
    assert_eq!(
        out,
        vec![
            SseEvent {
                event: None,
                data: "before".into()
            },
            SseEvent {
                event: Some("e".into()),
                data: "after".into()
            },
        ]
    );
    assert!(p.take_error().is_none());
}

#[test]
fn event_at_the_cap_is_kept() {
    let mut p = SseParser::new();
    let mut bytes = b"data: ".to_vec();
    // The line (field name included) is exactly at the cap.
    bytes.extend(std::iter::repeat_n(b'z', MAX_SSE_EVENT_BYTES - 6));
    bytes.extend(b"\n\n");
    let out = push_chunked(&mut p, &bytes, 1 << 16);
    assert!(p.take_error().is_none());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].data.len(), MAX_SSE_EVENT_BYTES - 6);
}

#[test]
fn custom_limit() {
    // The limit applies to whole lines, field name included.
    let mut p = SseParser::with_limit(10);
    assert!(p.push(b"data: 12345\n\n").is_empty());
    assert!(p.take_error().is_some());
    assert_eq!(p.push(b"data: ok\n\n").len(), 1);
}

/// 16 MiB with no newline, in 64 KiB chunks: < 200 ms (it took 8.7 s before).
#[test]
#[cfg_attr(debug_assertions, ignore = "timing is only meaningful in release")]
fn bench_16mib_without_newline_under_200ms() {
    let chunk = vec![b'x'; 64 * 1024];
    let mut best = f64::MAX;
    for _ in 0..3 {
        let mut p = SseParser::new();
        let t = Instant::now();
        assert!(p.push(b"data: ").is_empty());
        for _ in 0..(16 * 1024 / 64) {
            assert!(p.push(&chunk).is_empty());
        }
        let out = p.finish();
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        // 6 + 16 MiB is over the cap: dropped with an error, not buffered.
        assert!(out.is_empty());
        assert!(p.take_error().is_some());
    }
    println!("16 MiB without newline: {best:.1} ms");
    assert!(best < 200.0, "{best:.1} ms");
}

fn normal_events(mib: usize) -> Vec<u8> {
    let ev = b"event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello world\"}}\n\n";
    let mut s = Vec::with_capacity(mib << 20);
    while s.len() < mib << 20 {
        s.extend_from_slice(ev);
    }
    s
}

fn time_events(bytes: &[u8], chunk: usize) -> (f64, usize) {
    let mut best = f64::MAX;
    let mut n = 0;
    for _ in 0..3 {
        let mut p = SseParser::new();
        let t = Instant::now();
        n = push_chunked(&mut p, bytes, chunk).len();
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    (best, n)
}

/// 16 MiB of ordinary events scales linearly (4x the input, ~4x the time).
#[test]
#[cfg_attr(debug_assertions, ignore = "timing is only meaningful in release")]
fn bench_16mib_of_events_is_linear() {
    let small = normal_events(4);
    let big = normal_events(16);
    for chunk in [1500usize, 64 * 1024] {
        let (t4, n4) = time_events(&small, chunk);
        let (t16, n16) = time_events(&big, chunk);
        println!(
            "chunk {chunk}: 4 MiB {t4:.1} ms ({n4} events), 16 MiB {t16:.1} ms ({n16} events)"
        );
        assert!(n16 >= 4 * n4 - 4);
        assert!(
            t16 < t4 * 8.0 + 5.0,
            "not linear: {t4:.1} ms vs {t16:.1} ms"
        );
        assert!(t16 < 1_000.0, "{t16:.1} ms");
    }
}
