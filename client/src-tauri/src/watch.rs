use crate::ctx::Ctx;
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;
use std::time::Duration;

pub fn lines(buf: &[u8]) -> (Vec<Value>, usize) {
    let Some(end) = buf.iter().rposition(|b| *b == b'\n') else { return (vec![], 0) };
    let alerts = String::from_utf8_lossy(&buf[..end]).split('\n')
        .filter_map(|l| serde_json::from_str::<Value>(l.trim_start_matches('\u{feff}').trim()).ok())
        .filter_map(|j| crate::server::clean(&j)).collect();
    (alerts, end + 1)
}

pub fn start(ctx: Arc<Ctx>, file: String) {
    std::thread::spawn(move || {
        let mut offset = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let Ok(size) = std::fs::metadata(&file).map(|m| m.len()) else { continue };
            if size < offset { offset = 0; }   // rotated
            if size == offset { continue; }
            let Ok(mut f) = File::open(&file) else { continue };
            let mut buf = vec![0u8; ((size - offset) as usize).min(1 << 20)];
            if f.seek(SeekFrom::Start(offset)).is_err() || f.read_exact(&mut buf).is_err() { continue; }
            let (alerts, used) = lines(&buf);
            offset += used as u64;
            for a in alerts { ctx.on_alert(a); }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_whole_lines() {
        let (a, used) = lines(b"\xef\xbb\xbf{\"status\":\"Done\"}\nnot json\n{\"status\":\"Fai");
        assert_eq!((a.len(), used), (1, 30));
        assert_eq!(lines(b"{\"status\":\"x\"}").1, 0);
    }
}
