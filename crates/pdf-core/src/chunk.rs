//! Split PDF text into small passages and find the ones relevant to a question.
//! Everything here only reads the source documents.

use crate::{PdfError, Result};
use lopdf::Document;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const CHUNK_CHARS: usize = 1200;
pub const CHUNK_OVERLAP: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chunk {
    /// 1-based page the passage comes from.
    pub page: u32,
    /// Position of the passage within its page, starting at 0.
    pub index: u32,
    pub text: String,
}

/// Cut `text` into pieces of at most `max_chars` characters that overlap by about
/// `overlap`, preferring to break at a line end or a space.
pub fn split_text(text: &str, max_chars: usize, overlap: usize) -> Vec<String> {
    let chars: Vec<char> = text.trim().chars().collect();
    let max_chars = max_chars.max(1);
    let overlap = overlap.min(max_chars / 2);
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let hard_end = (start + max_chars).min(chars.len());
        let mut end = hard_end;
        if hard_end < chars.len() {
            let floor = start + max_chars / 2;
            let window = &chars[floor..hard_end];
            if let Some(pos) = window
                .iter()
                .rposition(|&c| c == '\n')
                .or_else(|| window.iter().rposition(|c| c.is_whitespace()))
            {
                end = floor + pos + 1;
            }
        }
        let piece: String = chars[start..end].iter().collect();
        if !piece.trim().is_empty() {
            out.push(piece.trim().to_string());
        }
        if end >= chars.len() {
            break;
        }
        start = end.saturating_sub(overlap).max(start + 1);
    }
    out
}

/// Extract every page of a PDF and split it into passages.
/// A scanned page without a text layer yields none.
pub fn chunk_pdf(path: &Path) -> Result<Vec<Chunk>> {
    if crate::requires_password(path)? {
        return Err(PdfError::PasswordRequired);
    }
    let doc = Document::load(path)?;
    let mut chunks = Vec::new();
    for page in doc.get_pages().into_keys() {
        let Ok(text) = doc.extract_text(&[page]) else {
            continue;
        };
        for (index, text) in split_text(&text, CHUNK_CHARS, CHUNK_OVERLAP)
            .into_iter()
            .enumerate()
        {
            chunks.push(Chunk {
                page,
                index: index as u32,
                text,
            });
        }
    }
    Ok(chunks)
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}')
}

/// Lowercase words; CJK characters count one by one since they are not space separated.
fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() && !is_cjk(c) {
            word.extend(c.to_lowercase());
            continue;
        }
        if !word.is_empty() {
            tokens.push(std::mem::take(&mut word));
        }
        if is_cjk(c) {
            tokens.push(c.to_string());
        }
    }
    if !word.is_empty() {
        tokens.push(word);
    }
    tokens
}

/// Indices of the passages that best match `query` (BM25), best first.
/// Passages sharing no word with the query are left out.
pub fn rank_passages(passages: &[&str], query: &str, limit: usize) -> Vec<usize> {
    let terms: HashSet<String> = tokenize(query)
        .into_iter()
        .filter(|t| t.chars().count() > 1 || t.chars().all(|c| is_cjk(c) || c.is_numeric()))
        .collect();
    let docs: Vec<Vec<String>> = passages.iter().map(|p| tokenize(p)).collect();
    let average = docs.iter().map(Vec::len).sum::<usize>() as f64 / docs.len().max(1) as f64;

    let mut found_in: HashMap<&str, usize> = HashMap::new();
    for doc in &docs {
        let unique: HashSet<&str> = doc.iter().map(String::as_str).collect();
        for term in &terms {
            if unique.contains(term.as_str()) {
                *found_in.entry(term.as_str()).or_default() += 1;
            }
        }
    }

    let total = docs.len() as f64;
    let mut scored: Vec<(f64, usize)> = docs
        .iter()
        .enumerate()
        .filter_map(|(i, doc)| {
            let score: f64 = found_in
                .iter()
                .map(|(term, &n)| {
                    let tf = doc.iter().filter(|t| t.as_str() == *term).count() as f64;
                    let idf = ((total - n as f64 + 0.5) / (n as f64 + 0.5) + 1.0).ln();
                    let norm = 1.2 * (0.25 + 0.75 * doc.len() as f64 / average.max(1.0));
                    idf * tf * 2.2 / (tf + norm)
                })
                .sum();
            (score > 0.0).then_some((score, i))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(limit).map(|(_, i)| i).collect()
}

/// PDF files under `dir`, subfolders included, sorted, at most `limit`.
/// Symbolic links are not followed.
pub fn list_pdfs(dir: &Path, limit: usize) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut queue = vec![(dir.to_path_buf(), 0_u32)];
    let mut first = true;
    while let Some((folder, depth)) = queue.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            // Only the chosen folder itself has to be readable.
            Err(err) if first => return Err(err.into()),
            Err(_) => continue,
        };
        first = false;
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() && depth < 8 {
                queue.push((path, depth + 1));
            } else if kind.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found.truncate(limit);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_keeps_all_words_and_respects_the_limit() {
        let text = (0..500).map(|i| format!("kata{i} ")).collect::<String>();
        let pieces = split_text(&text, 200, 40);
        assert!(pieces.len() > 1);
        assert!(pieces.iter().all(|p| p.chars().count() <= 200));
        for i in 0..500 {
            let word = format!("kata{i}");
            assert!(
                pieces
                    .iter()
                    .any(|p| p.split_whitespace().any(|w| w == word)),
                "{word} lost"
            );
        }
    }

    #[test]
    fn split_handles_empty_and_unbroken_text() {
        assert!(split_text("  \n ", 100, 10).is_empty());
        assert_eq!(split_text(&"é".repeat(250), 100, 0).len(), 3);
    }

    #[test]
    fn ranking_prefers_matching_passages() {
        let passages = [
            "Jadwal rapat bulanan.",
            "Total tagihan invoice adalah 5 juta rupiah.",
            "日本語の文書",
        ];
        assert_eq!(rank_passages(&passages, "berapa total tagihan?", 3), [1]);
        assert_eq!(rank_passages(&passages, "文書", 3), [2]);
        assert!(rank_passages(&passages, "zzz", 3).is_empty());
        assert_eq!(rank_passages(&passages, "5", 3), [1]);
    }

    #[test]
    fn chunks_a_real_pdf_without_touching_it() {
        let path = std::env::temp_dir().join(format!("paperbat-chunk-{}.pdf", std::process::id()));
        crate::create_sample_pdf(&path, 3).unwrap();
        let before = std::fs::read(&path).unwrap();
        let chunks = chunk_pdf(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(chunks.iter().map(|c| c.page).collect::<Vec<_>>(), [1, 2, 3]);
        std::fs::remove_file(path).unwrap();
    }
}
