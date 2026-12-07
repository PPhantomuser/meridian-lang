#[derive(Clone, Debug)]
enum Atom {
    Literal(char),
    Any,
    Digit,
    NonDigit,
    Word,
    NonWord,
    Space,
    NonSpace,
    Class { negated: bool, ranges: Vec<(char, char)> },
    Group(Vec<Vec<Node>>),
}

#[derive(Clone, Debug)]
struct Node {
    atom: Atom,
    min: usize,
    max: Option<usize>,
}

fn parse_class(chars: &[char], pos: &mut usize) -> Atom {
    *pos += 1; // skip '['
    let negated = if *pos < chars.len() && chars[*pos] == '^' {
        *pos += 1;
        true
    } else {
        false
    };
    let mut ranges = Vec::new();
    while *pos < chars.len() && chars[*pos] != ']' {
        let start = chars[*pos];
        *pos += 1;
        if *pos + 1 < chars.len() && chars[*pos] == '-' && chars[*pos + 1] != ']' {
            *pos += 1; // skip '-'
            let end = chars[*pos];
            *pos += 1;
            ranges.push((start, end));
        } else {
            ranges.push((start, start));
        }
    }
    if *pos < chars.len() && chars[*pos] == ']' {
        *pos += 1;
    }
    Atom::Class { negated, ranges }
}

fn parse_quantifier(chars: &[char], pos: &mut usize) -> (usize, Option<usize>) {
    if *pos >= chars.len() {
        return (1, Some(1));
    }
    match chars[*pos] {
        '*' => {
            *pos += 1;
            (0, None)
        }
        '+' => {
            *pos += 1;
            (1, None)
        }
        '?' => {
            *pos += 1;
            (0, Some(1))
        }
        '{' => {
            let save = *pos;
            *pos += 1;
            let mut min_s = String::new();
            while *pos < chars.len() && chars[*pos].is_ascii_digit() {
                min_s.push(chars[*pos]);
                *pos += 1;
            }
            if min_s.is_empty() || *pos >= chars.len() {
                *pos = save;
                return (1, Some(1));
            }
            let min = min_s.parse::<usize>().unwrap_or(1);
            if chars[*pos] == '}' {
                *pos += 1;
                return (min, Some(min));
            }
            if chars[*pos] == ',' {
                *pos += 1;
                let mut max_s = String::new();
                while *pos < chars.len() && chars[*pos].is_ascii_digit() {
                    max_s.push(chars[*pos]);
                    *pos += 1;
                }
                if *pos < chars.len() && chars[*pos] == '}' {
                    *pos += 1;
                    let max = if max_s.is_empty() {
                        None
                    } else {
                        Some(max_s.parse::<usize>().unwrap_or(min))
                    };
                    return (min, max);
                }
            }
            *pos = save;
            (1, Some(1))
        }
        _ => (1, Some(1)),
    }
}

fn parse_branches(chars: &[char], pos: &mut usize, stop_on_paren: bool) -> Vec<Vec<Node>> {
    let mut branches = Vec::new();
    let mut current = Vec::new();
    while *pos < chars.len() {
        let ch = chars[*pos];
        if stop_on_paren && ch == ')' {
            *pos += 1;
            break;
        }
        if ch == '|' {
            *pos += 1;
            branches.push(current);
            current = Vec::new();
            continue;
        }
        let atom = match ch {
            '.' => {
                *pos += 1;
                Atom::Any
            }
            '[' => parse_class(chars, pos),
            '(' => {
                *pos += 1;
                Atom::Group(parse_branches(chars, pos, true))
            }
            '\\' if *pos + 1 < chars.len() => {
                *pos += 1;
                let esc = chars[*pos];
                *pos += 1;
                match esc {
                    'd' => Atom::Digit,
                    'D' => Atom::NonDigit,
                    'w' => Atom::Word,
                    'W' => Atom::NonWord,
                    's' => Atom::Space,
                    'S' => Atom::NonSpace,
                    other => Atom::Literal(other),
                }
            }
            other => {
                *pos += 1;
                Atom::Literal(other)
            }
        };
        let (min, max) = parse_quantifier(chars, pos);
        current.push(Node { atom, min, max });
    }
    branches.push(current);
    branches
}

fn match_atom_char(atom: &Atom, c: char) -> bool {
    match atom {
        Atom::Literal(l) => c == *l,
        Atom::Any => c != '\n',
        Atom::Digit => c.is_ascii_digit(),
        Atom::NonDigit => !c.is_ascii_digit(),
        Atom::Word => c.is_ascii_alphanumeric() || c == '_',
        Atom::NonWord => !(c.is_ascii_alphanumeric() || c == '_'),
        Atom::Space => c.is_whitespace(),
        Atom::NonSpace => !c.is_whitespace(),
        Atom::Class { negated, ranges } => {
            let hit = ranges.iter().any(|(a, b)| c >= *a && c <= *b);
            if *negated { !hit } else { hit }
        }
        Atom::Group(_) => false,
    }
}

fn match_nodes(
    nodes: &[Node],
    text: &[char],
    tpos: usize,
    anchor_end: bool,
) -> Option<usize> {
    if nodes.is_empty() {
        if anchor_end && tpos != text.len() {
            return None;
        }
        return Some(tpos);
    }
    let first = &nodes[0];
    let rest = &nodes[1..];

    match &first.atom {
        Atom::Group(branches) => {
            if first.min == 1 && first.max == Some(1) {
                for br in branches {
                    let mut combined = br.clone();
                    combined.extend_from_slice(rest);
                    if let Some(end) = match_nodes(&combined, text, tpos, anchor_end) {
                        return Some(end);
                    }
                }
                None
            } else {
                // Repeat group lazily/greedily up to max
                let mut positions = vec![tpos];
                let limit = first.max.unwrap_or(text.len() - tpos + 1);
                for _ in 0..limit {
                    let cur = *positions.last().unwrap();
                    let mut matched_next = None;
                    for br in branches {
                        if let Some(next_pos) = match_nodes(br, text, cur, false) {
                            if next_pos > cur || first.max.is_some() {
                                matched_next = Some(next_pos);
                                break;
                            }
                        }
                    }
                    match matched_next {
                        Some(np) => positions.push(np),
                        None => break,
                    }
                }
                for count in (first.min..positions.len()).rev() {
                    if let Some(end) = match_nodes(rest, text, positions[count], anchor_end) {
                        return Some(end);
                    }
                }
                None
            }
        }
        _ => {
            let max_possible = first.max.unwrap_or(text.len() - tpos);
            let mut matched = 0usize;
            while matched < max_possible
                && tpos + matched < text.len()
                && match_atom_char(&first.atom, text[tpos + matched])
            {
                matched += 1;
            }
            if matched < first.min {
                return None;
            }
            for count in (first.min..=matched).rev() {
                if let Some(end) = match_nodes(rest, text, tpos + count, anchor_end) {
                    return Some(end);
                }
            }
            None
        }
    }
}

fn find_span(pattern: &str, text: &str, from_char: usize) -> Option<(usize, usize)> {
    let mut pat_chars: Vec<char> = pattern.chars().collect();
    let anchor_start = pat_chars.first() == Some(&'^');
    if anchor_start {
        pat_chars.remove(0);
    }
    let anchor_end = pat_chars.last() == Some(&'$') && (pat_chars.len() < 2 || pat_chars[pat_chars.len() - 2] != '\\');
    if anchor_end {
        pat_chars.pop();
    }
    let mut pos = 0;
    let branches = parse_branches(&pat_chars, &mut pos, false);
    let text_chars: Vec<char> = text.chars().collect();

    let start_limit = if anchor_start {
        if from_char > 0 {
            return None;
        }
        0
    } else {
        text_chars.len()
    };

    for start in from_char..=start_limit {
        for br in &branches {
            if let Some(end) = match_nodes(br, &text_chars, start, anchor_end) {
                return Some((start, end));
            }
        }
    }
    None
}

pub fn regex_match(pattern: &str, text: &str) -> bool {
    find_span(pattern, text, 0).is_some()
}

pub fn regex_find(pattern: &str, text: &str) -> Option<String> {
    let (s, e) = find_span(pattern, text, 0)?;
    Some(text.chars().skip(s).take(e - s).collect())
}

pub fn regex_replace(pattern: &str, text: &str, replacement: &str) -> String {
    let text_chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut idx = 0usize;
    while idx <= text_chars.len() {
        if let Some((s, e)) = find_span(pattern, text, idx) {
            for c in &text_chars[idx..s] {
                out.push(*c);
            }
            out.push_str(replacement);
            if e == idx {
                if idx < text_chars.len() {
                    out.push(text_chars[idx]);
                }
                idx += 1;
            } else {
                idx = e;
            }
        } else {
            for c in &text_chars[idx..] {
                out.push(*c);
            }
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_regex_lite_match_find_replace() {
        assert!(regex_match(r"^[a-z]+-\d{3}$", "meridian-021"));
        assert!(!regex_match(r"^[a-z]+-\d{3}$", "meridian-21"));
        assert_eq!(regex_find(r"\d+", "port=8080 ok"), Some("8080".to_string()));
        assert_eq!(regex_replace(r"\s+", "a   b\tc", "-"), "a-b-c");
    }
}
