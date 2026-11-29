//! The relaxed JSON PipeWire configs use (SPA JSON): bare words, `=` or `:`
//! between key and value, optional commas, `#` comments.

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Object(Vec<(String, Value)>),
    Array(Vec<Value>),
    /// A quoted string or a bare word (number, bool, identifier).
    Str(String),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_f32(&self) -> Option<f32> {
        self.as_str()?.parse().ok()
    }
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
    pub fn as_object(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Object(m) => Some(m),
            _ => None,
        }
    }
}

pub fn parse(src: &str) -> Result<Value, String> {
    let mut p = Parser { s: src.as_bytes(), i: 0 };
    p.skip();
    let v = if p.peek() == Some(b'{') || p.peek() == Some(b'[') {
        p.value()?
    } else {
        // A top level without braces is an object body.
        Value::Object(p.members(None)?)
    };
    Ok(v)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
    fn skip(&mut self) {
        while let Some(c) = self.peek() {
            if c == b'#' {
                while let Some(c) = self.peek() {
                    if c == b'\n' {
                        break;
                    }
                    self.i += 1;
                }
            } else if c.is_ascii_whitespace() || c == b',' {
                self.i += 1;
            } else {
                break;
            }
        }
    }
    fn value(&mut self) -> Result<Value, String> {
        self.skip();
        match self.peek() {
            Some(b'{') => {
                self.i += 1;
                Ok(Value::Object(self.members(Some(b'}'))?))
            }
            Some(b'[') => {
                self.i += 1;
                let mut out = Vec::new();
                loop {
                    self.skip();
                    match self.peek() {
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Value::Array(out));
                        }
                        None => return Err("unterminated array".into()),
                        _ => out.push(self.value()?),
                    }
                }
            }
            Some(_) => Ok(Value::Str(self.word()?)),
            None => Err("unexpected end".into()),
        }
    }
    fn members(&mut self, close: Option<u8>) -> Result<Vec<(String, Value)>, String> {
        let mut out = Vec::new();
        loop {
            self.skip();
            match self.peek() {
                c if c == close && close.is_some() => {
                    self.i += 1;
                    return Ok(out);
                }
                None if close.is_none() => return Ok(out),
                None => return Err("unterminated object".into()),
                _ => {}
            }
            let key = self.word()?;
            self.skip();
            if matches!(self.peek(), Some(b'=') | Some(b':')) {
                self.i += 1;
            }
            let v = self.value()?;
            out.push((key, v));
        }
    }
    fn word(&mut self) -> Result<String, String> {
        if self.peek() == Some(b'"') {
            self.i += 1;
            let mut out = Vec::new();
            loop {
                match self.peek() {
                    None => return Err("unterminated string".into()),
                    Some(b'"') => {
                        self.i += 1;
                        break;
                    }
                    Some(b'\\') => {
                        self.i += 1;
                        let c = self.peek().ok_or("bad escape")?;
                        out.push(match c {
                            b'n' => b'\n',
                            b't' => b'\t',
                            other => other,
                        });
                        self.i += 1;
                    }
                    Some(c) => {
                        out.push(c);
                        self.i += 1;
                    }
                }
            }
            return String::from_utf8(out).map_err(|e| e.to_string());
        }
        let start = self.i;
        while let Some(c) = self.peek() {
            if c.is_ascii_whitespace() || b"{}[]=:,\"#".contains(&c) {
                break;
            }
            self.i += 1;
        }
        if start == self.i {
            return Err(format!("unexpected byte at {}", self.i));
        }
        Ok(String::from_utf8_lossy(&self.s[start..self.i]).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_filter_chain_shapes() {
        let v = parse(r#"{ a = 1 b = "x y" c = [ "p:q" r ] d = { "K (dB)" = -2.5 } e: true }"#).unwrap();
        assert_eq!(v.get("a").unwrap().as_f32(), Some(1.0));
        assert_eq!(v.get("b").unwrap().as_str(), Some("x y"));
        assert_eq!(v.get("c").unwrap().as_array().unwrap().len(), 2);
        assert_eq!(v.get("d").unwrap().get("K (dB)").unwrap().as_f32(), Some(-2.5));
        assert_eq!(v.get("e").unwrap().as_str(), Some("true"));
    }
}
