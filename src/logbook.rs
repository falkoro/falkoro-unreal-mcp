use std::io::Write;
use std::path::PathBuf;

const MAX_LOG_BYTES: u64 = 256 * 1024;
const KEEP_LOG_BYTES: usize = 128 * 1024;
const MAX_LINE_CHARS: usize = 400;

pub struct Logbook {
    pub path: PathBuf,
    pub last_line: String,
}

impl Logbook {
    pub fn new(path: PathBuf) -> Self {
        Logbook {
            path,
            last_line: String::new(),
        }
    }

    pub fn append(&mut self, line: &str) {
        let line: String = line.chars().take(MAX_LINE_CHARS).collect();
        self.last_line = line.clone();
        if let Ok(meta) = std::fs::metadata(&self.path) {
            if meta.len() > MAX_LOG_BYTES {
                self.trim();
            }
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = writeln!(f, "{}", line);
        }
    }

    fn trim(&self) {
        if let Ok(data) = std::fs::read(&self.path) {
            let start = data.len().saturating_sub(KEEP_LOG_BYTES);
            let cut = data[start..]
                .iter()
                .position(|b| *b == b'\n')
                .map(|p| start + p + 1)
                .unwrap_or(start);
            let _ = std::fs::write(&self.path, &data[cut..]);
        }
    }
}
