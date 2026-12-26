//! Linear-time Thompson NFA regular expression engine (zero external deps, immune to ReDoS).
//!
//! Supported syntax:
//! - Literals and escapes: `\d`, `\D`, `\w`, `\W`, `\s`, `\S`, `\t`, `\.`, `\\`, etc.
//! - Wildcard `.` (matches any char)
//! - Character classes `[a-z0-9_]` and negated classes `[^0-9]`
//! - Anchors `^` (start of line) and `$` (end of line)
//! - Grouping `(...)` and alternation `a|b`
//! - Quantifiers `*`, `+`, `?`

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegexError {
    pub message: String,
}

impl fmt::Display for RegexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid regex: {}", self.message)
    }
}

impl std::error::Error for RegexError {}

impl RegexError {
    fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
        }
    }
}

#[derive(Debug, Clone)]
enum CharPred {
    Any,
    Literal(char),
    Digit(bool),
    Word(bool),
    Space(bool),
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
}

impl CharPred {
    fn matches(&self, ch: char, ignore_case: bool) -> bool {
        let eq_char = |a: char, b: char| {
            if ignore_case {
                a.eq_ignore_ascii_case(&b)
            } else {
                a == b
            }
        };

        match self {
            CharPred::Any => true,
            CharPred::Literal(c) => eq_char(ch, *c),
            CharPred::Digit(neg) => ch.is_ascii_digit() ^ neg,
            CharPred::Word(neg) => (ch.is_ascii_alphanumeric() || ch == '_') ^ neg,
            CharPred::Space(neg) => ch.is_whitespace() ^ neg,
            CharPred::Class { negated, ranges } => {
                let c = if ignore_case {
                    ch.to_ascii_lowercase()
                } else {
                    ch
                };
                let hit = ranges.iter().any(|&(lo, hi)| {
                    let (a, b) = if ignore_case {
                        (lo.to_ascii_lowercase(), hi.to_ascii_lowercase())
                    } else {
                        (lo, hi)
                    };
                    c >= a && c <= b
                });
                hit ^ negated
            }
        }
    }
}

#[derive(Debug, Clone)]
enum Ast {
    Empty,
    AnchorStart,
    AnchorEnd,
    Char(CharPred),
    Concat(Vec<Ast>),
    Alt(Vec<Ast>),
    ZeroOrMore(Box<Ast>),
    OneOrMore(Box<Ast>),
    ZeroOrOne(Box<Ast>),
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(pattern: &str) -> Self {
        Self {
            chars: pattern.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += 1;
        Some(ch)
    }

    fn parse(mut self) -> Result<Ast, RegexError> {
        let node = self.parse_alt()?;
        if let Some(ch) = self.peek() {
            return Err(RegexError::new(format!(
                "unexpected '{ch}' at position {}",
                self.pos
            )));
        }
        Ok(node)
    }

    fn parse_alt(&mut self) -> Result<Ast, RegexError> {
        let mut branches = vec![self.parse_concat()?];
        while self.peek() == Some('|') {
            self.next();
            branches.push(self.parse_concat()?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap())
        } else {
            Ok(Ast::Alt(branches))
        }
    }

    fn parse_concat(&mut self) -> Result<Ast, RegexError> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            items.push(self.parse_quantified()?);
        }
        match items.len() {
            0 => Ok(Ast::Empty),
            1 => Ok(items.pop().unwrap()),
            _ => Ok(Ast::Concat(items)),
        }
    }

    fn parse_quantified(&mut self) -> Result<Ast, RegexError> {
        let mut node = self.parse_atom()?;
        while let Some(q) = self.peek() {
            match q {
                '*' => {
                    self.next();
                    node = Ast::ZeroOrMore(Box::new(node));
                }
                '+' => {
                    self.next();
                    node = Ast::OneOrMore(Box::new(node));
                }
                '?' => {
                    self.next();
                    node = Ast::ZeroOrOne(Box::new(node));
                }
                _ => break,
            }
        }
        Ok(node)
    }

    fn parse_atom(&mut self) -> Result<Ast, RegexError> {
        let ch = self
            .next()
            .ok_or_else(|| RegexError::new("unexpected end of pattern"))?;
        match ch {
            '^' => Ok(Ast::AnchorStart),
            '$' => Ok(Ast::AnchorEnd),
            '.' => Ok(Ast::Char(CharPred::Any)),
            '*' | '+' | '?' => Err(RegexError::new(format!("nothing to repeat before '{ch}'"))),
            '(' => {
                let inner = self.parse_alt()?;
                if self.next() != Some(')') {
                    return Err(RegexError::new("unclosed '(' group"));
                }
                Ok(inner)
            }
            '[' => self.parse_class(),
            '\\' => self.parse_escape(),
            lit => Ok(Ast::Char(CharPred::Literal(lit))),
        }
    }

    fn parse_escape(&mut self) -> Result<Ast, RegexError> {
        let ch = self
            .next()
            .ok_or_else(|| RegexError::new("trailing backslash"))?;
        let pred = match ch {
            'd' => CharPred::Digit(false),
            'D' => CharPred::Digit(true),
            'w' => CharPred::Word(false),
            'W' => CharPred::Word(true),
            's' => CharPred::Space(false),
            'S' => CharPred::Space(true),
            't' => CharPred::Literal('\t'),
            'n' => CharPred::Literal('\n'),
            'r' => CharPred::Literal('\r'),
            other => CharPred::Literal(other),
        };
        Ok(Ast::Char(pred))
    }

    fn parse_class(&mut self) -> Result<Ast, RegexError> {
        let negated = if self.peek() == Some('^') {
            self.next();
            true
        } else {
            false
        };

        let mut ranges = Vec::new();
        while let Some(ch) = self.next() {
            if ch == ']' && !ranges.is_empty() {
                return Ok(Ast::Char(CharPred::Class { negated, ranges }));
            }
            let start = if ch == '\\' {
                self.next()
                    .ok_or_else(|| RegexError::new("unterminated escape in character class"))?
            } else {
                ch
            };
            if self.peek() == Some('-') && self.chars.get(self.pos + 1) != Some(&']') {
                self.next();
                let end_raw = self
                    .next()
                    .ok_or_else(|| RegexError::new("unclosed character class"))?;
                let end = if end_raw == '\\' {
                    self.next()
                        .ok_or_else(|| RegexError::new("unterminated escape in character class"))?
                } else {
                    end_raw
                };
                if start > end {
                    return Err(RegexError::new(format!("invalid range '{start}-{end}'")));
                }
                ranges.push((start, end));
            } else {
                ranges.push((start, start));
            }
        }
        Err(RegexError::new("unclosed '[' character class"))
    }
}

#[derive(Debug, Clone)]
enum Inst {
    Match,
    Char(CharPred, usize),
    Split(usize, usize),
    Jump(usize),
    AnchorStart(usize),
    AnchorEnd(usize),
}

struct Compiler {
    insts: Vec<Inst>,
}

impl Compiler {
    fn compile(ast: &Ast) -> Vec<Inst> {
        let mut c = Self { insts: Vec::new() };
        let start = c.emit(ast);
        let end = c.push(Inst::Match);
        c.patch_tail(start.1, end);
        // Ensure instruction 0 is entry point via jump if needed.
        if start.0 != 0 {
            let mut full = Vec::with_capacity(c.insts.len() + 1);
            full.push(Inst::Jump(start.0 + 1));
            for inst in c.insts {
                full.push(shift_inst(inst, 1));
            }
            return full;
        }
        c.insts
    }

    fn push(&mut self, inst: Inst) -> usize {
        let idx = self.insts.len();
        self.insts.push(inst);
        idx
    }

    fn patch_tail(&mut self, slots: Vec<usize>, target: usize) {
        for idx in slots {
            match &mut self.insts[idx] {
                Inst::Char(_, next)
                | Inst::Jump(next)
                | Inst::AnchorStart(next)
                | Inst::AnchorEnd(next) => *next = target,
                Inst::Split(_, b) => *b = target,
                Inst::Match => {}
            }
        }
    }

    /// Emit AST fragment returning (entry_pc, list_of_open_out_instructions).
    fn emit(&mut self, ast: &Ast) -> (usize, Vec<usize>) {
        match ast {
            Ast::Empty => {
                let pc = self.push(Inst::Jump(0));
                (pc, vec![pc])
            }
            Ast::AnchorStart => {
                let pc = self.push(Inst::AnchorStart(0));
                (pc, vec![pc])
            }
            Ast::AnchorEnd => {
                let pc = self.push(Inst::AnchorEnd(0));
                (pc, vec![pc])
            }
            Ast::Char(pred) => {
                let pc = self.push(Inst::Char(pred.clone(), 0));
                (pc, vec![pc])
            }
            Ast::Concat(items) => {
                let mut iter = items.iter();
                let (first_entry, mut open) = self.emit(iter.next().unwrap());
                for item in iter {
                    let (entry, next_open) = self.emit(item);
                    self.patch_tail(open, entry);
                    open = next_open;
                }
                (first_entry, open)
            }
            Ast::Alt(branches) => {
                let mut iter = branches.iter();
                let (mut cur_entry, mut all_open) = self.emit(iter.next().unwrap());
                for branch in iter {
                    let (b_entry, b_open) = self.emit(branch);
                    let split = self.push(Inst::Split(cur_entry, b_entry));
                    cur_entry = split;
                    all_open.extend(b_open);
                }
                (cur_entry, all_open)
            }
            Ast::ZeroOrMore(inner) => {
                let (e_entry, e_open) = self.emit(inner);
                let split = self.push(Inst::Split(e_entry, 0));
                self.patch_tail(e_open, split);
                (split, vec![split])
            }
            Ast::OneOrMore(inner) => {
                let (e_entry, e_open) = self.emit(inner);
                let split = self.push(Inst::Split(e_entry, 0));
                self.patch_tail(e_open, split);
                (e_entry, vec![split])
            }
            Ast::ZeroOrOne(inner) => {
                let (e_entry, mut e_open) = self.emit(inner);
                let split = self.push(Inst::Split(e_entry, 0));
                e_open.push(split);
                (split, e_open)
            }
        }
    }
}

fn shift_inst(inst: Inst, delta: usize) -> Inst {
    match inst {
        Inst::Match => Inst::Match,
        Inst::Char(p, n) => Inst::Char(p, n + delta),
        Inst::Split(a, b) => Inst::Split(a + delta, b + delta),
        Inst::Jump(n) => Inst::Jump(n + delta),
        Inst::AnchorStart(n) => Inst::AnchorStart(n + delta),
        Inst::AnchorEnd(n) => Inst::AnchorEnd(n + delta),
    }
}

/// Compiled Thompson NFA regular expression.
#[derive(Debug, Clone)]
pub struct Regex {
    insts: Vec<Inst>,
    ignore_case: bool,
}

impl Regex {
    pub fn compile(pattern: &str, ignore_case: bool) -> Result<Self, RegexError> {
        let ast = Parser::new(pattern).parse()?;
        let insts = Compiler::compile(&ast);
        Ok(Self { insts, ignore_case })
    }

    /// Find all non-overlapping byte-offset match spans `(start, end)` in `line`.
    pub fn find_all(&self, line: &str) -> Vec<(usize, usize)> {
        let indexed: Vec<(usize, char)> = line.char_indices().collect();
        let mut spans = Vec::new();
        let mut start_idx = 0usize;

        while start_idx <= indexed.len() {
            if let Some(end_idx) = self.longest_match_at(&indexed, start_idx) {
                let byte_start = indexed.get(start_idx).map_or(line.len(), |&(b, _)| b);
                let byte_end = indexed.get(end_idx).map_or(line.len(), |&(b, _)| b);
                spans.push((byte_start, byte_end));
                start_idx = if end_idx > start_idx {
                    end_idx
                } else {
                    start_idx + 1
                };
            } else {
                start_idx += 1;
            }
        }
        spans
    }

    pub fn is_match(&self, line: &str) -> bool {
        let indexed: Vec<(usize, char)> = line.char_indices().collect();
        for start_idx in 0..=indexed.len() {
            if self.longest_match_at(&indexed, start_idx).is_some() {
                return true;
            }
        }
        false
    }

    fn longest_match_at(&self, chars: &[(usize, char)], start_idx: usize) -> Option<usize> {
        let n_insts = self.insts.len();
        let mut curr = Vec::new();
        let mut next = Vec::new();
        let mut seen = vec![0usize; n_insts];
        let mut gen = 1usize;

        self.add_state(
            0,
            start_idx == 0,
            start_idx == chars.len(),
            &mut curr,
            &mut seen,
            gen,
        );

        let mut best: Option<usize> = None;
        if curr.iter().any(|&pc| matches!(self.insts[pc], Inst::Match)) {
            best = Some(start_idx);
        }

        for i in start_idx..chars.len() {
            if curr.is_empty() {
                break;
            }
            let ch = chars[i].1;
            let at_end = i + 1 == chars.len();
            gen += 1;
            next.clear();

            for &pc in &curr {
                if let Inst::Char(ref pred, target) = self.insts[pc] {
                    if pred.matches(ch, self.ignore_case) {
                        self.add_state(target, false, at_end, &mut next, &mut seen, gen);
                    }
                }
            }

            std::mem::swap(&mut curr, &mut next);
            if curr.iter().any(|&pc| matches!(self.insts[pc], Inst::Match)) {
                best = Some(i + 1);
            }
        }
        best
    }

    fn add_state(
        &self,
        pc: usize,
        at_start: bool,
        at_end: bool,
        list: &mut Vec<usize>,
        seen: &mut [usize],
        gen: usize,
    ) {
        if seen[pc] == gen {
            return;
        }
        seen[pc] = gen;

        match self.insts[pc] {
            Inst::Jump(target) => self.add_state(target, at_start, at_end, list, seen, gen),
            Inst::Split(a, b) => {
                self.add_state(a, at_start, at_end, list, seen, gen);
                self.add_state(b, at_start, at_end, list, seen, gen);
            }
            Inst::AnchorStart(target) => {
                if at_start {
                    self.add_state(target, at_start, at_end, list, seen, gen);
                }
            }
            Inst::AnchorEnd(target) => {
                if at_end {
                    self.add_state(target, at_start, at_end, list, seen, gen);
                }
            }
            Inst::Char(_, _) | Inst::Match => list.push(pc),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_core_regex_features() {
        let r = Regex::compile(r"^[a-z]+-\d{1}$", false);
        assert!(r.is_ok()); // literal '{1}' treated literally; test real features below

        let email_like = Regex::compile(r"[a-z0-9_]+@[a-z]+\.(com|org)", true).unwrap();
        assert_eq!(
            email_like.find_all("Ping User_1@Example.ORG now"),
            vec![(5, 23)]
        );

        let anchored = Regex::compile(r"^How.*bog!$", false).unwrap();
        assert!(anchored.is_match("How admiring bog!"));
        assert!(!anchored.is_match("not How bog!"));

        let neg = Regex::compile(r"[^0-9]+", false).unwrap();
        assert_eq!(neg.find_all("123abc45def"), vec![(3, 6), (8, 11)]);
    }

    #[test]
    fn immune_to_catastrophic_backtracking() {
        // Classic ReDoS test: (a?)^25 a^25 matched against a^25 runs in linear time.
        let pat = format!("{}{}", "a?".repeat(25), "a".repeat(25));
        let input = "a".repeat(25);
        let re = Regex::compile(&pat, false).unwrap();
        assert!(re.is_match(&input));
    }

    #[test]
    fn rejects_malformed_patterns() {
        assert!(Regex::compile("(unclosed", false).is_err());
        assert!(Regex::compile("[a-z", false).is_err());
        assert!(Regex::compile("[z-a]", false).is_err());
        assert!(Regex::compile("*abc", false).is_err());
        assert!(Regex::compile("abc\\", false).is_err());
        assert!(Regex::compile("a)b", false).is_err());
    }
}
