const INVALID: &str = "Invalid amount. Enter a finite, non-negative number or expression";

pub(super) fn parse(input: &str) -> Result<f64, &'static str> {
    let normalized = input.replace(',', ".");
    let mut parser = Parser(normalized.trim());
    parser.take('+');
    let value = parser.expression(0)?;
    if !parser.0.is_empty() || value < 0. {
        return Err(INVALID);
    }
    Ok(value)
}

struct Parser<'a>(&'a str);

impl Parser<'_> {
    fn take(&mut self, token: char) -> bool {
        if let Some(rest) = self.0.strip_prefix(token) {
            self.0 = rest.trim_start();
            true
        } else {
            false
        }
    }

    fn expression(&mut self, depth: u8) -> Result<f64, &'static str> {
        if depth > 32 {
            return Err("Invalid amount. Too many nested parentheses");
        }
        let mut value = self.product(depth)?;
        loop {
            if self.take('+') {
                value += self.product(depth)?;
            } else if self.take('-') {
                value -= self.product(depth)?;
            } else {
                return Ok(value);
            }
            if !value.is_finite() {
                return Err(INVALID);
            }
        }
    }

    fn product(&mut self, depth: u8) -> Result<f64, &'static str> {
        let mut value = self.atom(depth)?;
        loop {
            let divide = self.take('/');
            if !divide && !self.take('*') {
                return Ok(value);
            }
            let right = self.atom(depth)?;
            if divide && right == 0. {
                return Err("Invalid amount. Division by zero");
            }
            let next = if divide { value / right } else { value * right };
            if !next.is_finite() || (next == 0. && value != 0. && right != 0.) {
                return Err(INVALID);
            }
            value = next;
        }
    }

    fn atom(&mut self, depth: u8) -> Result<f64, &'static str> {
        if self.take('(') {
            let value = self.expression(depth + 1)?;
            return self.take(')').then_some(value).ok_or(INVALID);
        }
        let text = self.0;
        let mantissa = text.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        let digits = &text[..text.len() - mantissa.len()];
        let rest = if let Some(exp) = mantissa.strip_prefix(['e', 'E']) {
            exp.strip_prefix(['+', '-'])
                .unwrap_or(exp)
                .trim_start_matches(|c: char| c.is_ascii_digit())
        } else {
            mantissa
        };
        let value = text[..text.len() - rest.len()]
            .parse::<f64>()
            .map_err(|_| INVALID)?;
        if !value.is_finite() || (value == 0. && digits.bytes().any(|c| matches!(c, b'1'..=b'9'))) {
            return Err(INVALID);
        }
        self.0 = rest.trim_start();
        Ok(value)
    }
}

#[test]
fn precedence_and_limits() {
    for (expression, expected) in [
        ("100+50*2", 200.),
        ("(100 + 50) * 2", 300.),
        ("10/2/5", 1.),
        ("9 - 3 - 1", 5.),
        ("1e-3+2,5", 2.501),
        ("0e-99", 0.),
        ("0.00", 0.),
        ("1e-200", 1e-200),
    ] {
        assert_eq!(parse(expression), Ok(expected));
    }
    for bad in [
        "1/0",
        "2-3",
        "1e-999",
        "-1e-999",
        "1,1e-999",
        "1e308*2",
        "1e-200/1e200",
        "2(3)",
        "2++3",
        "1 2",
        "()",
        "1+",
        "1.2.3",
        "2+cmd()",
        "1e+",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    assert!(parse(&format!("{}1{}", "(".repeat(1000), ")".repeat(1000))).is_err());
}
