//! Words, and vectors made from words. Everything here is computed on this computer.

use std::hash::{DefaultHasher, Hash, Hasher};

const STOP: &str = "a an and any are as at be been but by can could did do does for from had has have he her him how i if in into is it its \
 me my no not of on or our out show tell give list find see saw seen that the their them then there these they this those to us was we were what \
 when where which who whom why will with would you your please about happen happened happening anything something everything event events alert \
 alerts come came go went all ever just also during while between around many much often times time number count total camera cameras zone zones \
 area areas site too last recent recently latest newest first since ago day days hour hours night week weeks month months year years after before until till than more most say says";

pub fn is_stop(word: &str) -> bool {
    STOP.split_whitespace().any(|s| s == word)
}

pub fn words(text: &str) -> Vec<String> {
    event_store::glossary::plain(text).split(' ').filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Cuts common English endings: "trucks" and "truck" meet, "waiting" and "waits" too.
pub fn stem(word: &str) -> String {
    let mut w = word.trim_end_matches("'s").to_string();
    for (ending, instead) in [("ies", "y"), ("sses", "ss"), ("ing", ""), ("ed", ""), ("es", ""), ("s", ""), ("ly", ""), ("e", "")] {
        if w.len() >= ending.len() + 3 && w.ends_with(ending) && !(ending == "s" && w.ends_with("ss")) {
            w.truncate(w.len() - ending.len());
            w.push_str(instead);
            break;
        }
    }
    w
}

/// Stems of the words that carry meaning.
pub fn stems(text: &str) -> Vec<String> {
    words(text).iter().filter(|w| !is_stop(w)).map(|w| stem(w)).collect()
}

/// SEAM (neural embedding model): a local model implements this trait. The name is stored
/// with the index, and another name leads to a new index.
pub trait Embedder {
    fn name(&self) -> &'static str;
    fn embed(&self, text: &str) -> Vec<f32>;
}

/// Hashed word stems and letter groups. Finds words that look alike, not words that mean
/// the same: that part is done by the glossary.
pub struct HashEmbedder;

const SIZE: usize = 384;

impl Embedder for HashEmbedder {
    fn name(&self) -> &'static str {
        "hash-384-v1"
    }

    fn embed(&self, text: &str) -> Vec<f32> {
        let mut v = vec![0f32; SIZE];
        let mut add = |part: &str, weight: f32| {
            let mut h = DefaultHasher::new();
            part.hash(&mut h);
            let h = h.finish();
            v[(h % SIZE as u64) as usize] += if h >> 63 == 0 { weight } else { -weight };
        };
        for s in stems(text) {
            add(&s, 1.0);
            let letters: Vec<char> = format!("^{s}$").chars().collect();
            letters.windows(3).for_each(|w| add(&w.iter().collect::<String>(), 0.35));
        }
        let length = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if length > 0.0 {
            v.iter_mut().for_each(|x| *x /= length);
        }
        v
    }
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Number of single-letter changes, up to 3.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 2 {
        return 3;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = before + usize::from(x != y);
            before = row[j + 1];
            row[j + 1] = cost.min(row[j] + 1).min(before + 1);
        }
    }
    row[b.len()].min(3)
}

/// Is `w` a typing mistake of `k`? A short word with one other letter is mostly another word:
/// "roof" is no "room" and "near" is no "bear". A letter that is missing, too much or swapped is.
pub fn mistyped(w: &str, k: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (w.chars().collect(), k.chars().collect());
    let differ: Vec<usize> = if a.len() == b.len() { (0..a.len()).filter(|&i| a[i] != b[i]).collect() } else { vec![] };
    if let [i, j] = differ[..] {
        if j == i + 1 && a[i] == b[j] && a[j] == b[i] {
            return true;
        }
    }
    match a.len() {
        0..6 => a.len() != b.len() && distance(w, k) == 1,
        6 => distance(w, k) == 1,
        _ => distance(w, k) <= 2,
    }
}

/// Roughly how many tokens a language model would count.
pub fn tokens(text: &str) -> usize {
    text.len().div_ceil(4)
}

/// E-mail addresses and long numbers do not belong into the index.
pub fn mask(text: &str) -> String {
    let private = |w: &str| {
        let digits = w.chars().filter(char::is_ascii_digit).count();
        w.contains('@') && w.contains('.') || digits >= 7 && !w.contains(':')
    };
    text.split_inclusive(char::is_whitespace).map(|w| if private(w) { "[removed] ".into() } else { w.to_string() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_of_a_word_meet() {
        for (a, b) in [("trucks", "truck"), ("waiting", "waits"), ("policies", "policy"), ("closed", "closing"), ("rules", "rule")] {
            assert_eq!(stem(a), stem(b), "{a} {b}");
        }
    }

    #[test]
    fn a_typing_mistake_is_near() {
        assert_eq!((distance("loadng", "loading"), distance("dock", "dock"), distance("cat", "loading")), (1, 0, 3));
    }

    #[test]
    fn another_word_is_no_typing_mistake() {
        for (w, k) in [("truk", "truck"), ("trukc", "truck"), ("loadng", "loading"), ("yesteday", "yesterday"), ("doock", "dock")] {
            assert!(mistyped(w, k), "{w} {k}");
        }
        for (w, k) in [("roof", "room"), ("near", "bear"), ("lock", "dock"), ("trick", "truck"), ("coat", "boat"), ("kitchen", "truck"), ("", "dock")] {
            assert!(!mistyped(w, k), "{w} {k}");
        }
    }

    #[test]
    fn similar_sentences_are_closer() {
        let e = |t: &str| HashEmbedder.embed(t);
        let q = e("truck waiting at the dock");
        assert!(cosine(&q, &e("a truck waits at the loading dock")) > cosine(&q, &e("person in the stock room")) + 0.2);
    }

    #[test]
    fn addresses_and_long_numbers_are_removed() {
        assert_eq!(mask("Call 98765 43210 or 9876543210, mail a.b@example.com today"), "Call 98765 43210 or [removed] mail [removed] today");
    }
}
