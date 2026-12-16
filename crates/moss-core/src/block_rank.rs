//! Lexicographic base-62 fractional indexing for concurrent block ordering.
//!
//! Ranks are strictly ordered ASCII strings from `0-9A-Za-z`. Every rank ends
//! with a character greater than `'0'` so a midpoint between any two distinct
//! strings always exists without overflow.

use std::collections::HashMap;

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const MIN_DIGIT: usize = 0; // '0'
const MAX_DIGIT: usize = 61; // 'z'

fn digit_index(byte: u8) -> Option<usize> {
    match byte {
        b'0'..=b'9' => Some((byte - b'0') as usize),
        b'A'..=b'Z' => Some(10 + (byte - b'A') as usize),
        b'a'..=b'z' => Some(36 + (byte - b'a') as usize),
        _ => None,
    }
}

/// Check whether `rank` is a valid non-empty base-62 rank string.
pub fn is_valid_rank(rank: &str) -> bool {
    !rank.is_empty()
        && rank.bytes().all(|b| digit_index(b).is_some())
        && rank.as_bytes().last() != Some(&DIGITS[MIN_DIGIT])
}

/// Compute a rank strictly between `prev` and `next`.
///
/// Precondition: if both are `Some`, `prev < next` and both are valid ranks.
pub fn between(prev: Option<&str>, next: Option<&str>) -> String {
    let a = prev.map(str::as_bytes).unwrap_or(&[]);
    let b = next.map(str::as_bytes).unwrap_or(&[]);
    debug_assert!(
        prev.is_none() || next.is_none() || prev.unwrap() < next.unwrap(),
        "prev rank must be strictly less than next rank: {prev:?} vs {next:?}"
    );

    let mut out = Vec::with_capacity(a.len().max(b.len()) + 2);
    let mut i = 0usize;
    loop {
        let lo = if i < a.len() {
            digit_index(a[i]).unwrap_or(MIN_DIGIT)
        } else {
            MIN_DIGIT
        };
        let hi = if next.is_some() && i < b.len() {
            digit_index(b[i]).unwrap_or(MAX_DIGIT + 1)
        } else {
            MAX_DIGIT + 1
        };

        if hi > lo + 1 {
            let mid = lo + (hi - lo) / 2;
            out.push(DIGITS[mid]);
            break;
        }
        out.push(DIGITS[lo]);
        i += 1;
    }

    // Never leave a trailing '0' (keeps infinite subdivision invariant intact).
    if out.last() == Some(&DIGITS[MIN_DIGIT]) {
        out.push(DIGITS[(MAX_DIGIT + 1) / 2]);
    }
    String::from_utf8(out).expect("base-62 bytes are valid UTF-8")
}

/// Generate `count` evenly spaced ranks strictly between `prev` and `next`.
pub fn generate_between(prev: Option<&str>, next: Option<&str>, count: usize) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![between(prev, next)];
    }
    let mut out = vec![String::new(); count];
    fill_balanced(prev, next, &mut out);
    out
}

fn fill_balanced(prev: Option<&str>, next: Option<&str>, slice: &mut [String]) {
    if slice.is_empty() {
        return;
    }
    let mid_idx = slice.len() / 2;
    let mid_rank = between(prev, next);
    slice[mid_idx] = mid_rank.clone();
    let (left, right_with_mid) = slice.split_at_mut(mid_idx);
    let right = &mut right_with_mid[1..];
    fill_balanced(prev, Some(&mid_rank), left);
    fill_balanced(Some(&mid_rank), next, right);
}

/// Assign strictly increasing ranks for `ordered_ids`, preserving the largest
/// already-ordered subset of existing ranks to minimize sync churn.
pub fn assign_ranks(existing: &HashMap<String, String>, ordered_ids: &[String]) -> Vec<String> {
    let n = ordered_ids.len();
    if n == 0 {
        return Vec::new();
    }

    // Collect indices that currently have valid existing ranks.
    let candidates: Vec<(usize, &str)> = ordered_ids
        .iter()
        .enumerate()
        .filter_map(|(idx, id)| {
            existing
                .get(id)
                .filter(|r| is_valid_rank(r))
                .map(|r| (idx, r.as_str()))
        })
        .collect();

    // Longest strictly increasing subsequence of existing ranks so untouched blocks keep their rank.
    let keep = longest_strictly_increasing_indices(&candidates);
    let mut ranks = vec![String::new(); n];
    let mut anchored = vec![false; n];
    for pos in keep {
        let (orig_idx, rank) = candidates[pos];
        ranks[orig_idx] = rank.to_owned();
        anchored[orig_idx] = true;
    }

    // Fill unanchored gaps between neighboring anchors.
    let mut i = 0;
    while i < n {
        if anchored[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && !anchored[i] {
            i += 1;
        }
        let end = i; // exclusive
        let prev = if start > 0 {
            Some(ranks[start - 1].as_str())
        } else {
            None
        };
        let next = if end < n {
            Some(ranks[end].as_str())
        } else {
            None
        };
        let generated = generate_between(prev, next, end - start);
        for (offset, rank) in generated.into_iter().enumerate() {
            ranks[start + offset] = rank;
        }
    }

    ranks
}

fn longest_strictly_increasing_indices(items: &[(usize, &str)]) -> Vec<usize> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut tails: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; items.len()];

    for (i, &(_, rank)) in items.iter().enumerate() {
        let pos = tails.partition_point(|&tail_idx| items[tail_idx].1 < rank);
        if pos > 0 {
            prev[i] = Some(tails[pos - 1]);
        }
        if pos == tails.len() {
            tails.push(i);
        } else {
            tails[pos] = i;
        }
    }

    let mut result = Vec::with_capacity(tails.len());
    let mut cur = tails.last().copied();
    while let Some(idx) = cur {
        result.push(idx);
        cur = prev[idx];
    }
    result.reverse();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn between_maintains_strict_order_under_repeated_bisection() {
        let first = between(None, None);
        let second = between(Some(&first), None);
        assert!(first < second);
        let mut lo = first;
        let hi = second;
        for _ in 0..200 {
            let mid = between(Some(&lo), Some(&hi));
            assert!(is_valid_rank(&mid), "invalid rank {mid:?}");
            assert!(lo < mid && mid < hi, "{lo:?} < {mid:?} < {hi:?}");
            lo = mid;
        }
    }

    #[test]
    fn between_prepends_repeatedly_without_losing_order() {
        let mut hi = between(None, None);
        for _ in 0..100 {
            let lo = between(None, Some(&hi));
            assert!(is_valid_rank(&lo));
            assert!(lo < hi, "{lo:?} < {hi:?}");
            hi = lo;
        }
    }

    #[test]
    fn generate_between_produces_strictly_sorted_ranks() {
        let ranks = generate_between(None, None, 100);
        assert_eq!(ranks.len(), 100);
        for w in ranks.windows(2) {
            assert!(is_valid_rank(&w[0]) && is_valid_rank(&w[1]));
            assert!(w[0] < w[1], "{} >= {}", w[0], w[1]);
        }
    }

    #[test]
    fn assign_ranks_preserves_untouched_blocks_on_insert_and_reorder() {
        let ids: Vec<String> = (0..5).map(|i| format!("b{i}")).collect();
        let initial = assign_ranks(&HashMap::new(), &ids);
        let existing: HashMap<String, String> =
            ids.iter().cloned().zip(initial.iter().cloned()).collect();

        // Insert a new block between b1 and b2.
        let with_insert = vec![
            "b0".into(),
            "b1".into(),
            "new".into(),
            "b2".into(),
            "b3".into(),
            "b4".into(),
        ];
        let next = assign_ranks(&existing, &with_insert);
        assert_eq!(next[0], existing["b0"]);
        assert_eq!(next[1], existing["b1"]);
        assert_eq!(next[3], existing["b2"]);
        assert_eq!(next[4], existing["b3"]);
        assert_eq!(next[5], existing["b4"]);
        assert!(next[1] < next[2] && next[2] < next[3]);

        // Move b4 to the front: b0..b3 stay anchored, only b4 changes rank.
        let moved = vec![
            "b4".into(),
            "b0".into(),
            "b1".into(),
            "b2".into(),
            "b3".into(),
        ];
        let reordered = assign_ranks(&existing, &moved);
        assert_eq!(reordered[1], existing["b0"]);
        assert_eq!(reordered[2], existing["b1"]);
        assert_eq!(reordered[3], existing["b2"]);
        assert_eq!(reordered[4], existing["b3"]);
        assert!(reordered[0] < reordered[1]);
    }
}
