//! Ask's calculator: + - * / ^ (also x, × and ÷), brackets, percentages
//! ("18% of 240", "240 + 15%"), sqrt and a few more functions, hex and
//! binary numbers, base changes ("255 to hex") and unit conversions from
//! `registry/units.json` ("72 f to c", "5 km in mi"). It reads the text
//! itself and never runs it as code; text it cannot read is not maths, so it
//! gives no answer rather than an error, and "100" alone is a search, not a sum.

use crate::json::Value;

/// The longest text read as maths, and the deepest nesting.
const LONGEST: usize = 128;
const DEEPEST: usize = 16;

/// An answer: `text` is shown and copied, `detail` says how it was read.
#[derive(Debug, PartialEq)]
pub struct Answer {
    /// The result, with its unit when converted.
    pub text: String,
    /// A short line under it.
    pub detail: String,
}

/// One unit from the registry.
struct Unit {
    label: String,
    dim: String,
    factor: f64,
    offset: f64,
    names: Vec<String>,
}

/// The units `registry/units.json` lists.
#[derive(Default)]
pub struct Units {
    list: Vec<Unit>,
}

impl Units {
    /// Reads the registry; entries missing a label, dimension or factor are left out.
    pub fn from(v: &Value) -> Units {
        let list = v
            .get("units")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .filter_map(|u| {
                Some(Unit {
                    label: u.str_of("label")?.to_string(),
                    dim: u.str_of("dim")?.to_string(),
                    factor: u.get("factor")?.as_f64().filter(|f| *f != 0.0)?,
                    offset: u.get("offset").and_then(Value::as_f64).unwrap_or(0.0),
                    names: u
                        .get("names")
                        .and_then(Value::as_array)
                        .unwrap_or(&[])
                        .iter()
                        .filter_map(|n| n.as_str().map(str::to_lowercase))
                        .collect(),
                })
            })
            .collect();
        Units { list }
    }

    fn find(&self, name: &str) -> Option<&Unit> {
        self.list.iter().find(|u| u.names.iter().any(|n| n == name))
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Word(String),
    Op(char),
}

/// Why a reading stopped: not maths at all, or maths with a problem to show.
#[derive(Debug, PartialEq)]
enum Fail {
    NotMaths,
    Problem(String),
}

/// The answer for `query`: `None` when it is not maths, `Some(Err(why))`
/// when it is but has no answer (such as dividing by zero).
pub fn answer(query: &str, units: &Units) -> Option<Result<Answer, String>> {
    let q = query.trim();
    if q.is_empty() || q.chars().count() > LONGEST || !q.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let toks = tokens(q)?;
    let n = toks.len();
    if n >= 3 {
        if let (Tok::Word(join), Tok::Word(target)) = (&toks[n - 2], &toks[n - 1]) {
            if matches!(join.as_str(), "to" | "in" | "as" | "into") {
                return convert(&toks[..n - 2], target, units);
            }
        }
    }
    // Plain maths needs an operator or a function past a leading sign.
    let body = match toks.first() {
        Some(Tok::Op('-' | '+')) => &toks[1..],
        _ => &toks[..],
    };
    let has_op = body.iter().any(|t| match t {
        Tok::Op(c) => !matches!(c, '(' | ')'),
        Tok::Word(w) => function(w).is_some() || w == "of" || w == "x",
        Tok::Num(_) => false,
    });
    // A bare percentage ("125%") is a value, such as a text size, not a sum.
    let bare_percent = matches!(body, [Tok::Num(_), Tok::Op('%')]);
    if !has_op || bare_percent {
        return None;
    }
    finish(eval(&toks).map(|v| Answer {
        text: show(v, 10),
        detail: "Enter copies it".into(),
    }))
}

fn finish(r: Result<Answer, Fail>) -> Option<Result<Answer, String>> {
    match r {
        Ok(a) => Some(Ok(a)),
        Err(Fail::Problem(why)) => Some(Err(why)),
        Err(Fail::NotMaths) => None,
    }
}

fn convert(head: &[Tok], target: &str, units: &Units) -> Option<Result<Answer, String>> {
    if let Some((prefix, radix)) = base(target) {
        return finish(eval(head).and_then(|v| {
            if v.fract() != 0.0 {
                return Err(Fail::Problem("Only whole numbers change base".into()));
            }
            if v.abs() >= 9_007_199_254_740_992.0 {
                return Err(Fail::Problem("Too large to change base exactly".into()));
            }
            let sign = if v < 0.0 { "-" } else { "" };
            let n = v.abs() as u64;
            let digits = match radix {
                16 => format!("{n:x}"),
                8 => format!("{n:o}"),
                2 => format!("{n:b}"),
                _ => n.to_string(),
            };
            Ok(Answer {
                text: format!("{sign}{prefix}{digits}"),
                detail: "Enter copies it".into(),
            })
        }));
    }
    let to = units.find(target)?;
    let Some((Tok::Word(name), amount)) = head.split_last() else {
        return None;
    };
    let from = units.find(name)?;
    if amount.is_empty() {
        return None;
    }
    if from.dim != to.dim {
        return Some(Err(format!(
            "{} and {} measure different things",
            from.label, to.label
        )));
    }
    finish(eval(amount).and_then(|v| {
        let base = v * from.factor + from.offset;
        if from.dim == "temperature" && base < 0.0 {
            return Err(Fail::Problem("That is below absolute zero".into()));
        }
        let out = (base - to.offset) / to.factor;
        if !out.is_finite() {
            return Err(Fail::Problem("Too large to show".into()));
        }
        Ok(Answer {
            text: format!("{} {}", show(out, 6), to.label),
            detail: format!("{} {} in {}", show(v, 10), from.label, to.label),
        })
    }))
}

fn base(word: &str) -> Option<(&'static str, u32)> {
    match word {
        "hex" | "hexadecimal" => Some(("0x", 16)),
        "dec" | "decimal" => Some(("", 10)),
        "bin" | "binary" => Some(("0b", 2)),
        "oct" | "octal" => Some(("0o", 8)),
        _ => None,
    }
}

fn function(word: &str) -> Option<fn(f64) -> f64> {
    Some(match word {
        "sqrt" | "√" => f64::sqrt,
        "abs" => f64::abs,
        "round" => f64::round,
        "floor" => f64::floor,
        "ceil" => f64::ceil,
        "ln" => f64::ln,
        "log" => f64::log10,
        "exp" => f64::exp,
        _ => return None,
    })
}

fn tokens(text: &str) -> Option<Vec<Tok>> {
    let c: Vec<char> = text.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '0' && matches!(c.get(i + 1), Some('x' | 'X' | 'b' | 'B' | 'o' | 'O')) {
            let radix = match c[i + 1] {
                'x' | 'X' => 16,
                'o' | 'O' => 8,
                _ => 2,
            };
            let mut j = i + 2;
            while c.get(j).is_some_and(|d| d.is_digit(radix)) {
                j += 1;
            }
            let digits: String = c[i + 2..j].iter().collect();
            if digits.is_empty() {
                return None;
            }
            out.push(Tok::Num(u64::from_str_radix(&digits, radix).ok()? as f64));
            i = j;
        } else if ch.is_ascii_digit() || (ch == '.' && digit(i + 1)) {
            let mut j = i;
            let mut dot = false;
            loop {
                if digit(j) {
                    j += 1;
                } else if c.get(j) == Some(&'.') && !dot && digit(j + 1) {
                    dot = true;
                    j += 1;
                } else if c.get(j) == Some(&',')
                    && !dot
                    && digit(j + 1)
                    && digit(j + 2)
                    && digit(j + 3)
                    && !digit(j + 4)
                {
                    // 1,234: a thousands comma.
                    j += 1;
                } else {
                    break;
                }
            }
            if matches!(c.get(j), Some('e' | 'E')) {
                let mut k = j + 1;
                if matches!(c.get(k), Some('+' | '-')) {
                    k += 1;
                }
                if digit(k) {
                    while digit(k) {
                        k += 1;
                    }
                    j = k;
                }
            }
            let s: String = c[i..j].iter().filter(|x| **x != ',').collect();
            out.push(Tok::Num(s.parse().ok()?));
            i = j;
        } else if ch.is_alphabetic() || ch == '°' || ch == '√' {
            let mut j = i + 1;
            while c.get(j).is_some_and(|x| x.is_alphabetic() || *x == '°') {
                j += 1;
            }
            out.push(Tok::Word(c[i..j].iter().collect::<String>().to_lowercase()));
            i = j;
        } else if "+-*/^%()×÷−".contains(ch) {
            out.push(Tok::Op(match ch {
                '×' => '*',
                '÷' => '/',
                '−' => '-',
                other => other,
            }));
            i += 1;
        } else {
            return None;
        }
    }
    Some(out)
}

/// A value, and whether it is a bare percentage (so "240 + 15%" adds 15% of 240).
#[derive(Clone, Copy)]
struct Val {
    v: f64,
    pct: bool,
}

struct Parser<'a> {
    toks: &'a [Tok],
    at: usize,
    depth: usize,
}

fn eval(toks: &[Tok]) -> Result<f64, Fail> {
    if toks.is_empty() {
        return Err(Fail::NotMaths);
    }
    let mut p = Parser {
        toks,
        at: 0,
        depth: 0,
    };
    let v = p.expr()?.v;
    if p.at != toks.len() {
        return Err(Fail::NotMaths);
    }
    if v.is_nan() {
        return Err(Fail::Problem("No real answer".into()));
    }
    if !v.is_finite() {
        return Err(Fail::Problem("Too large to show".into()));
    }
    Ok(v)
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn op(&mut self, ops: &str) -> Option<char> {
        match self.peek() {
            Some(Tok::Op(c)) if ops.contains(*c) => {
                let c = *c;
                self.at += 1;
                Some(c)
            }
            _ => None,
        }
    }

    fn expr(&mut self) -> Result<Val, Fail> {
        let mut left = self.term()?;
        while let Some(op) = self.op("+-") {
            let right = self.term()?;
            let sign = if op == '+' { 1.0 } else { -1.0 };
            left = Val {
                v: if right.pct {
                    left.v * (1.0 + sign * right.v)
                } else {
                    left.v + sign * right.v
                },
                pct: false,
            };
        }
        Ok(left)
    }

    fn term(&mut self) -> Result<Val, Fail> {
        let mut left = self.unary()?;
        loop {
            let times = match self.peek() {
                Some(Tok::Op('*')) => true,
                Some(Tok::Op('/')) => false,
                Some(Tok::Word(w)) if w == "x" || w == "of" => true,
                _ => break,
            };
            self.at += 1;
            let right = self.unary()?;
            if !times && right.v == 0.0 {
                return Err(Fail::Problem("Cannot divide by zero".into()));
            }
            left = Val {
                v: if times {
                    left.v * right.v
                } else {
                    left.v / right.v
                },
                pct: false,
            };
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Val, Fail> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(Fail::NotMaths);
        }
        let out = match self.op("+-") {
            Some('-') => self.unary().map(|x| Val { v: -x.v, ..x }),
            Some(_) => self.unary(),
            None => self.power(),
        };
        self.depth -= 1;
        out
    }

    fn power(&mut self) -> Result<Val, Fail> {
        let base = self.postfix()?;
        if self.op("^").is_some() {
            let exp = self.unary()?;
            return Ok(Val {
                v: base.v.powf(exp.v),
                pct: false,
            });
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<Val, Fail> {
        let x = self.primary()?;
        if self.op("%").is_some() {
            return Ok(Val {
                v: x.v / 100.0,
                pct: true,
            });
        }
        Ok(x)
    }

    fn primary(&mut self) -> Result<Val, Fail> {
        let plain = |v| Ok(Val { v, pct: false });
        match self.peek().cloned() {
            Some(Tok::Num(n)) => {
                self.at += 1;
                plain(n)
            }
            Some(Tok::Op('(')) => {
                self.at += 1;
                let v = self.expr()?;
                if self.op(")").is_none() {
                    return Err(Fail::NotMaths);
                }
                plain(v.v)
            }
            Some(Tok::Word(w)) => {
                self.at += 1;
                match w.as_str() {
                    "pi" | "π" => plain(std::f64::consts::PI),
                    "e" => plain(std::f64::consts::E),
                    _ => {
                        let f = function(&w).ok_or(Fail::NotMaths)?;
                        // "sqrt(4)^2" squares the root: a bracketed argument is the
                        // function's whole input; "sqrt 16 + 1" takes the next value.
                        let arg = if matches!(self.peek(), Some(Tok::Op('('))) {
                            self.primary()?
                        } else {
                            self.unary()?
                        };
                        plain(f(arg.v))
                    }
                }
            }
            _ => Err(Fail::NotMaths),
        }
    }
}

/// `x` with at most `sig` significant digits (whole numbers in full),
/// trailing zeros trimmed; very large or small numbers in e notation.
pub fn show(x: f64, sig: usize) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let a = x.abs();
    if !(1e-6..1e15).contains(&a) {
        let s = format!("{:.*e}", sig.saturating_sub(1), x);
        let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
        let mantissa = if mantissa.contains('.') {
            mantissa.trim_end_matches('0').trim_end_matches('.')
        } else {
            mantissa
        };
        return format!("{mantissa}e{exp}");
    }
    let decimals = (sig as i32 - 1 - a.log10().floor() as i32).clamp(0, 15) as usize;
    let s = format!("{x:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn units() -> Units {
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("registry/units.json"),
        )
        .unwrap();
        Units::from(&json::parse(&text).unwrap())
    }

    fn says(q: &str) -> String {
        match answer(q, &units()) {
            Some(Ok(a)) => a.text,
            Some(Err(why)) => format!("problem: {why}"),
            None => "not maths".into(),
        }
    }

    #[test]
    fn sums_follow_the_usual_order() {
        assert_eq!(says("24 * 18"), "432");
        assert_eq!(says("2 + 3 * 4"), "14");
        assert_eq!(says("(2 + 3) * 4"), "20");
        assert_eq!(says("2 ^ 3 ^ 2"), "512", "powers group from the right");
        assert_eq!(says("-2^2"), "-4");
        assert_eq!(says("2^-1"), "0.5");
        assert_eq!(says("0.1 + 0.2"), "0.3");
        assert_eq!(says("7 / 2"), "3.5");
        assert_eq!(says("3 x 4"), "12");
        assert_eq!(says("6 ÷ 4 × 2"), "3");
        assert_eq!(says("1,234 + 1"), "1235");
        assert_eq!(says("sqrt 16 + 1"), "5");
        assert_eq!(says("sqrt(2)"), "1.414213562");
        assert_eq!(says("2 * pi"), "6.283185307");
        assert_eq!(says("1e3 + 1"), "1001");
        assert_eq!(says("2^60"), "1.152921505e18");
        assert_eq!(says("10^20 * 3"), "3e20");
    }

    #[test]
    fn percentages_read_the_way_people_say_them() {
        assert_eq!(says("18% of 240"), "43.2");
        assert_eq!(says("240 + 15%"), "276");
        assert_eq!(says("240 - 25%"), "180");
        assert_eq!(says("50% * 8"), "4");
    }

    #[test]
    fn units_and_bases_convert() {
        assert_eq!(says("72 f to c"), "22.2222 °C");
        assert_eq!(says("100 c in f"), "212 °F");
        assert_eq!(says("0 k to c"), "-273.15 °C");
        assert_eq!(says("5 km in mi"), "3.10686 mi");
        assert_eq!(says("12 in to cm"), "30.48 cm");
        assert_eq!(says("2.3 MiB to KB"), "2411.72 KB");
        assert_eq!(says("1 GiB in MiB"), "1024 MiB");
        assert_eq!(says("90 min to h"), "1.5 h");
        assert_eq!(says("(1 + 1) lb to kg"), "0.907185 kg");
        assert_eq!(says("0xff to dec"), "255");
        assert_eq!(says("255 to hex"), "0xff");
        assert_eq!(says("10 to binary"), "0b1010");
        assert_eq!(says("0b101 + 1"), "6");
        assert_eq!(
            says("1.5 to hex"),
            "problem: Only whole numbers change base"
        );
        assert_eq!(
            says("5 kg to km"),
            "problem: kg and km measure different things"
        );
    }

    #[test]
    fn problems_are_said_plainly_and_other_text_is_not_maths() {
        assert_eq!(says("1 / 0"), "problem: Cannot divide by zero");
        assert_eq!(says("sqrt(-1)"), "problem: No real answer");
        assert_eq!(says("10^400"), "problem: Too large to show");
        for q in [
            "100",
            "-5",
            "text 125",
            "look abyss",
            "calendar",
            "mp3",
            "3d printing",
            "2-step",
            "covid-19",
            "1/2 moon",
            "5 km",
            "2 +",
            "(1 + 2",
            "12 to banana",
            "",
        ] {
            assert_eq!(says(q), "not maths", "{q:?}");
        }
        let deep = format!("{}1{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(
            says(&deep),
            "not maths",
            "nesting past the limit is not read"
        );
        assert_eq!(says(&"1+".repeat(80)), "not maths", "too long");
    }

    #[test]
    fn numbers_show_without_noise() {
        assert_eq!(show(43.2, 10), "43.2");
        assert_eq!(show(-0.0, 10), "0");
        assert_eq!(show(1e-12, 10), "1e-12");
        assert_eq!(show(22.222222222, 6), "22.2222");
        assert_eq!(show(1_099_511_627_776.0, 10), "1099511627776");
    }

    #[test]
    fn review_fixes_hold() {
        assert_eq!(says("floor(2.9)^2"), "4");
        assert_eq!(says("round(1.6)^2"), "4");
        assert_eq!(says("sqrt(4)%"), "0.02");
        assert_eq!(says("sqrt 16 + 1"), "5");
        assert!(
            answer("125%", &units()).is_none(),
            "a bare percentage is a value"
        );
        assert_eq!(says("0XFF + 1"), "256");
        assert_eq!(says("0o12 + 0"), "10");
        assert_eq!(says("0B101 + 1"), "6");
        assert_eq!(says("0.000000123456 * 1"), "1.23456e-7");
        assert_eq!(says("0.00123456789 * 1"), "0.00123456789");
        let cold = answer("-300 c to k", &units()).unwrap();
        assert_eq!(cold, Err("That is below absolute zero".into()));
        let big = answer("2^60 to hex", &units()).unwrap();
        assert_eq!(big, Err("Too large to change base exactly".into()));
    }
}
