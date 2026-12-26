//! Small text parser for Valve's KeyValues format (VDF/ACF files).
//!
//! Only what the Steam scanner needs: quoted or bare tokens, nested blocks,
//! and `//` line comments.

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum VdfValue {
    Str(String),
    Object(Vec<(String, VdfValue)>),
}

impl VdfValue {
    /// Find a key in an object. Keys compare without case.
    pub fn get(&self, key: &str) -> Option<&VdfValue> {
        match self {
            VdfValue::Object(entries) => entries
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            VdfValue::Str(_) => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            VdfValue::Str(s) => Some(s),
            VdfValue::Object(_) => None,
        }
    }

    /// Entries of an object, in file order.
    pub fn entries(&self) -> &[(String, VdfValue)] {
        match self {
            VdfValue::Object(entries) => entries,
            VdfValue::Str(_) => &[],
        }
    }
}

/// Parse a VDF/ACF document into a top-level object.
pub fn parse(text: &str) -> Result<VdfValue> {
    let mut parser = Parser {
        bytes: text.as_bytes(),
        pos: 0,
    };
    let entries = parser.parse_block(true)?;
    Ok(VdfValue::Object(entries))
}

enum Token {
    Open,
    Close,
    Str(String),
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        loop {
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
            let is_comment = self.pos + 1 < self.bytes.len()
                && self.bytes[self.pos] == b'/'
                && self.bytes[self.pos + 1] == b'/';
            if is_comment {
                while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn next_token(&mut self) -> Result<Option<Token>> {
        self.skip_ws();
        let Some(&b) = self.bytes.get(self.pos) else {
            return Ok(None);
        };
        match b {
            b'{' => {
                self.pos += 1;
                Ok(Some(Token::Open))
            }
            b'}' => {
                self.pos += 1;
                Ok(Some(Token::Close))
            }
            b'"' => {
                self.pos += 1;
                let mut out: Vec<u8> = Vec::new();
                loop {
                    let Some(&c) = self.bytes.get(self.pos) else {
                        return Err(Error::Invalid("vdf: unclosed string".into()));
                    };
                    self.pos += 1;
                    if c == b'"' {
                        break;
                    }
                    if c == b'\\' {
                        if let Some(&e) = self.bytes.get(self.pos) {
                            self.pos += 1;
                            match e {
                                b'"' => out.push(b'"'),
                                b'\\' => out.push(b'\\'),
                                b'n' => out.push(b'\n'),
                                b't' => out.push(b'\t'),
                                other => out.push(other),
                            }
                        }
                    } else {
                        out.push(c);
                    }
                }
                let s = String::from_utf8(out)
                    .map_err(|_| Error::Invalid("vdf: bad text in string".into()))?;
                Ok(Some(Token::Str(s)))
            }
            _ => {
                let start = self.pos;
                while self.pos < self.bytes.len() {
                    let c = self.bytes[self.pos];
                    if c.is_ascii_whitespace() || c == b'{' || c == b'}' || c == b'"' {
                        break;
                    }
                    self.pos += 1;
                }
                let s = String::from_utf8_lossy(&self.bytes[start..self.pos]).to_string();
                Ok(Some(Token::Str(s)))
            }
        }
    }

    fn parse_block(&mut self, top: bool) -> Result<Vec<(String, VdfValue)>> {
        let mut entries = Vec::new();
        loop {
            match self.next_token()? {
                None => {
                    if top {
                        break;
                    }
                    return Err(Error::Invalid("vdf: block is not closed".into()));
                }
                Some(Token::Close) => {
                    if top {
                        return Err(Error::Invalid("vdf: unexpected }".into()));
                    }
                    break;
                }
                Some(Token::Open) => {
                    return Err(Error::Invalid("vdf: { without a key".into()));
                }
                Some(Token::Str(key)) => match self.next_token()? {
                    Some(Token::Open) => {
                        let inner = self.parse_block(false)?;
                        entries.push((key, VdfValue::Object(inner)));
                    }
                    Some(Token::Str(value)) => entries.push((key, VdfValue::Str(value))),
                    Some(Token::Close) | None => {
                        return Err(Error::Invalid(format!("vdf: key '{key}' has no value")));
                    }
                },
            }
        }
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_blocks_and_escapes() {
        let text = r#"
        // a comment
        "libraryfolders"
        {
            "0"
            {
                "path"      "C:\\Program Files (x86)\\Steam"
                "label"     "Main"
            }
            "1" "D:\\SteamLibrary"
        }
        "#;
        let doc = parse(text).unwrap();
        let folders = doc.get("libraryfolders").unwrap();
        let zero = folders.get("0").unwrap();
        assert_eq!(zero.get("path").unwrap().as_str(), Some("C:\\Program Files (x86)\\Steam"));
        assert_eq!(zero.get("label").unwrap().as_str(), Some("Main"));
        assert_eq!(folders.get("1").unwrap().as_str(), Some("D:\\SteamLibrary"));
        assert!(doc.get("missing").is_none());
    }

    #[test]
    fn key_lookup_ignores_case() {
        let doc = parse("\"AppState\" { \"appID\" \"620\" \"Name\" \"Portal 2\" }").unwrap();
        let state = doc.get("appstate").unwrap();
        assert_eq!(state.get("APPID").unwrap().as_str(), Some("620"));
        assert_eq!(state.get("name").unwrap().as_str(), Some("Portal 2"));
    }

    #[test]
    fn bad_input_is_an_error() {
        assert!(parse("\"AppState\" { \"appid\" \"1\"").is_err());
        assert!(parse("\"key\"").is_err());
        assert!(parse("\"a\" \"b\"").is_ok());
        assert!(parse("\"a\" { \"b\" \"unclosed }").is_err());
    }
}
