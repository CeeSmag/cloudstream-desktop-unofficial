//! The last files downloaded in this run. Leaving the player deletes the saved subtitles; opening
//! the same title again must not take the same files from the site a second time.

use std::collections::VecDeque;

/// All kept files together; an Arabic one of a film is about 100 KB.
const MOST_BYTES: usize = 1024 * 1024;
const MOST_FILES: usize = 16;

/// A small memory of downloads, the oldest forgotten first.
#[derive(Debug, Default)]
pub(crate) struct DownloadMemory {
    files: VecDeque<(String, Vec<u8>)>,
}

impl DownloadMemory {
    pub(crate) fn get(&self, address: &str) -> Option<Vec<u8>> {
        let found = self.files.iter().find(|(known, _)| known == address);
        found.map(|(_, body)| body.clone())
    }

    /// Keeps `body`, unless it is so large that nothing else would fit.
    pub(crate) fn put(&mut self, address: &str, body: &[u8]) {
        self.files.retain(|(known, _)| known != address);
        if body.len() > MOST_BYTES / 2 {
            return;
        }
        self.files.push_back((address.to_owned(), body.to_vec()));
        while self.bytes() > MOST_BYTES || self.files.len() > MOST_FILES {
            self.files.pop_front();
        }
    }

    fn bytes(&self) -> usize {
        self.files.iter().map(|(_, body)| body.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_stays_within_its_size_and_number() {
        let mut memory = DownloadMemory::default();
        for n in 0..100 {
            memory.put(&format!("small {n}"), b"text");
        }
        assert_eq!(memory.files.len(), MOST_FILES);
        assert_eq!(memory.get("small 99"), Some(b"text".to_vec()));
        assert_eq!(memory.get("small 1"), None);

        let large = vec![0; MOST_BYTES / 2];
        for n in 0..4 {
            memory.put(&format!("large {n}"), &large);
            assert!(memory.bytes() <= MOST_BYTES);
        }
        assert!(memory.get("large 3").is_some());
        memory.put("huge", &vec![0; MOST_BYTES / 2 + 1]);
        assert!(memory.get("huge").is_none() && memory.get("large 3").is_some());
    }

    #[test]
    fn put_the_same_file_again_replaces_it() {
        let mut memory = DownloadMemory::default();
        memory.put("a", b"old");
        memory.put("a", b"new");
        assert_eq!(memory.get("a"), Some(b"new".to_vec()));
        assert_eq!(memory.files.len(), 1);
    }
}
