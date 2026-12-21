//! Line splitting for the incremental SSE parser.

/// Remove and return the first complete line from `buf` (without its
/// terminator). Handles `\n`, `\r\n` and a lone `\r`. A trailing `\r` is left
/// in the buffer because the matching `\n` may arrive in the next chunk.
/// Lines are only decoded once complete, so UTF-8 sequences split across
/// chunks are never broken.
pub(crate) fn take_line(buf: &mut Vec<u8>) -> Option<String> {
    let pos = buf.iter().position(|&b| b == b'\n' || b == b'\r')?;
    let term_len = if buf[pos] == b'\r' {
        match buf.get(pos + 1) {
            Some(b'\n') => 2,
            Some(_) => 1,
            None => return None,
        }
    } else {
        1
    };
    let line = String::from_utf8_lossy(&buf[..pos]).into_owned();
    buf.drain(..pos + term_len);
    Some(line)
}
