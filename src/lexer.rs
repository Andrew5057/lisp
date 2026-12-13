use std::fmt;
use std::iter::{Enumerate, Peekable};
use thiserror::Error;

/// Lexes characters into [`Token`]s.
///
/// Implements [`Iterator`]. Each call to [`Lexer::next`] returns a new token. `next` can also
/// return an error. If it does, it is recommended to stop requesting tokens from the lexer. If
/// lazy processing is not necessary, converting the `Lexer` into a [`Result<V, LexError>`] with
/// [`Iterator::collect`] (or [`Result::from_iter`]) is a reasonable approach to error handling.
///
/// # Examples
///
/// Creating a lexer:
///
/// ```rust
/// use lisp::lexer::Lexer;
///
/// let add_program = "(+ 1 2)";
/// // Can be passed to anything expecting an Iterator<Item = Token>
/// let mut lexer = Lexer::new(add_program.chars());
/// ```
///
/// [`Iterator::collect`]ing into a [`Vec<Token>`], using [`Result`] as an intermediary.
///
/// ```rust
/// use lisp::lexer::{Lexer, Token, tokens};
///
/// let define_program = "(define x 3)";
/// let mut lexer = Lexer::new(define_program.chars());
/// let tokens: Result<Vec<_>, _> = lexer.collect();
/// assert_eq!(tokens, Ok(vec![
///     tokens::LEFT_PAREN,
///     Token::Symbol("define".to_owned()),
///     Token::Symbol("x".to_owned()),
///     Token::Int(3).to_owned(),
///     tokens::RIGHT_PAREN
/// ]));
/// ```
///
/// The above pattern, but resulting in a [`Err`]/[`LexError`] rather than `Ok(Vec<Token>)`.
///
/// ```rust
/// use lisp::lexer::{LexError, Lexer};
///
/// let invalid_syntax = "(define x 1a)";
/// let mut lexer = Lexer::new(invalid_syntax.chars());
/// let result: Result<Vec<_>, _> = lexer.collect();
/// assert_eq!(result, Err(LexError::InvalidChar{ index: 11, character: 'a'}));;
/// ```
///
/// Manually iterating calling `next` (generally not necessary).
///
/// ```rust
/// use lisp::lexer::{Lexer, Token, tokens};
///
/// let print_program = "(println #t)";
/// let mut lexer = Lexer::new(print_program.chars());
/// assert_eq!(lexer.next(), Some(Ok(tokens::LEFT_PAREN)));
/// assert_eq!(lexer.next(), Some(Ok(Token::Symbol("println".to_owned()))));
/// assert_eq!(lexer.next(), Some(Ok(tokens::TRUE)));
/// assert_eq!(lexer.next(), Some(Ok(tokens::RIGHT_PAREN)));
/// assert!(lexer.next().is_none());
/// ```
#[must_use = "lexers are lazy and do nothing unless consumed"]
pub struct Lexer<I: Iterator> {
    char_stream: Peekable<Enumerate<I>>,
}

impl<I: Iterator<Item = char>> Lexer<I> {
    /// Creates a `Lexer` that iterates over characters from the given iterator.
    pub fn new(char_stream: impl IntoIterator<IntoIter = I>) -> Self {
        Self {
            char_stream: char_stream.into_iter().enumerate().peekable(),
        }
    }

    #[must_use = "peeking does not consume characters"]
    fn peek_char(&mut self) -> Option<char> {
        self.char_stream.peek().map(|&(_, character)| character)
    }

    fn skip_whitespace(&mut self) {
        while let Some(c) = self.peek_char()
            && c.is_whitespace()
        {
            self.char_stream.next();
        }
    }

    fn read_to_delimiter(&mut self) -> String {
        let mut string = String::new();
        while let Some(c) = self.peek_char()
            && !is_delimiter(c)
        {
            string.push(c);
            self.char_stream.next();
        }
        string
    }

    fn try_lex_int(&mut self, first_digit: char) -> Result<Token, LexError> {
        let first_digit = first_digit
            .to_digit(10)
            .expect("c should be an ASCII digit");
        let mut sum: i32 = first_digit
            .try_into()
            .expect("first_digit should be in 0..=0");
        while let Some(digit) = self.peek_char() {
            let next_digit: i32 = match digit.to_digit(10) {
                None => break,
                Some(d) => d.try_into().expect("should be an ASCII digit"),
            };
            sum = 10 * sum + next_digit;
            self.char_stream.next();
        }
        match self.char_stream.peek() {
            Some(&(_, c)) if is_delimiter(c) => Ok(Token::Int(sum)),
            None => Ok(Token::Int(sum)),
            next => Err(next.copied().into()),
        }
    }

    fn try_lex_negative_int(&mut self) -> Result<Token, LexError> {
        let positive_int = match self.char_stream.next() {
            Some((_, c)) if c.is_ascii_digit() => self.try_lex_int(c),
            next => Err(next.into()),
        };
        match positive_int? {
            Token::Int(int) => Ok(Token::Int(-int)),
            _ => unreachable!("try_lex_int returns either None or an Int"),
        }
    }

    fn try_lex_pound(&mut self) -> Result<Token, LexError> {
        self.char_stream.next().map_or_else(
            || Err(LexError::UnexpectedTermination),
            |pound_type| match pound_type {
                (_, 't') => match self.char_stream.peek() {
                    Some(&(_, c)) if is_delimiter(c) => Ok(tokens::TRUE),
                    None => Ok(tokens::TRUE),
                    next => Err(next.copied().into()),
                },
                (_, 'f') => match self.char_stream.peek() {
                    Some(&(_, c)) if is_delimiter(c) => Ok(tokens::TRUE),
                    None => Ok(tokens::FALSE),
                    next => Err(next.copied().into()),
                },
                next => Err(next.into()),
            },
        )
    }

    fn try_lex_string(&mut self) -> Result<Token, LexError> {
        let mut string = String::new();
        while let Some((_, next)) = self.char_stream.next() {
            match next {
                '"' => {
                    return Ok(Token::String(string));
                }
                '\\' => {
                    string.push(self.try_escape()?);
                }
                _ => {
                    string.push(next);
                }
            }
        }
        Err(LexError::UnexpectedTermination)
    }

    fn try_escape(&mut self) -> Result<char, LexError> {
        self.char_stream.next().map_or(
            Err(LexError::UnexpectedTermination),
            |(index, character)| escape_character(character).ok_or((index, character).into()),
        )
    }

    #[must_use = "if you just want to discard, use read_to_delimiter"]
    fn lex_symbol(&mut self, first_char: char) -> Token {
        let mut string = self.read_to_delimiter();
        string.insert(0, first_char);
        Token::Symbol(string)
    }
}

impl<I: Iterator<Item = char>> Iterator for Lexer<I> {
    type Item = Result<Token, LexError>;

    /// Lexes the next token from the character stream. Returns `None` if every character has been
    /// lexed successfully.
    ///
    /// # Errors
    /// Returns a [`LexError`] if it runs out of characters before they can all be lexed or if it
    /// encounters invalid characters.
    fn next(&mut self) -> Option<Self::Item> {
        self.skip_whitespace();

        self.char_stream.next().map(|(_, next)| match next {
            '(' => Ok(tokens::LEFT_PAREN),
            '[' => Ok(tokens::LEFT_BRACKET),
            '{' => Ok(tokens::LEFT_BRACE),
            ')' => Ok(tokens::RIGHT_PAREN),
            ']' => Ok(tokens::RIGHT_BRACKET),
            '}' => Ok(tokens::RIGHT_BRACE),
            '0' | '1' | '2' | '3' | '4' | '5' | '6' | '7' | '8' | '9' => self.try_lex_int(next),
            '-' => {
                if self.peek_char().is_some_and(|c| c.is_ascii_digit()) {
                    self.try_lex_negative_int()
                } else {
                    Ok(self.lex_symbol('-'))
                }
            }
            '#' => self.try_lex_pound(),
            '"' => self.try_lex_string(),
            c => Ok(self.lex_symbol(c)),
        })
    }
}

/// A lexed token in a Lisp program.
#[derive(Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
#[non_exhaustive]
pub enum Token {
    /// A left grouping symbol of the given type: `(`, `[`, or `{`.
    LeftParen(ParenType),
    /// A right grouping symbol of the given type: `)`, `]`, or `}`.
    RightParen(ParenType),
    /// A signed integer value like `1` or `-1`.
    Int(i32),
    /// A symbol like `list` or `map`.
    ///
    /// Must not start with a delimiter or hash.
    Symbol(String),
    /// A boolean constant #t or #f.
    Bool(bool),
    /// A quote-delimited string value like `"foo"` or `"bar"`.
    ///
    /// Permits escape characters:
    /// - `\\` is a backslash.
    /// - `\"` is a double quote.
    /// - `\n` is a newline.
    /// - `\r` is a carriage return.
    /// - `\t` is a tab.
    String(String),
}

pub mod tokens {
    //! Shorthands for commonly-used [`Token`]s. (Specifically, those with unit terminals.)
    use super::{ParenType, Token};

    /// Left round parenthesis.
    pub const LEFT_PAREN: Token = Token::LeftParen(ParenType::Paren);
    /// Right round parenthesis.
    pub const RIGHT_PAREN: Token = Token::RightParen(ParenType::Paren);
    /// Left square bracket.
    pub const LEFT_BRACKET: Token = Token::LeftParen(ParenType::Bracket);
    /// Right square bracket.
    pub const RIGHT_BRACKET: Token = Token::RightParen(ParenType::Bracket);
    /// Left curly brace.
    pub const LEFT_BRACE: Token = Token::LeftParen(ParenType::Brace);
    /// Right curly brace.
    pub const RIGHT_BRACE: Token = Token::RightParen(ParenType::Brace);
    /// The constant #t.
    pub const TRUE: Token = Token::Bool(true);
    /// The constant #f.
    pub const FALSE: Token = Token::Bool(false);
}

/// A type of grouping symbol.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Default, Debug)]
pub enum ParenType {
    /// Round parentheses: `(` and `)`.
    #[default]
    Paren,
    /// Square brackets: `[` and `]`.
    Bracket,
    /// Curly braces: `{` and `}`.
    Brace,
}

impl fmt::Display for ParenType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Paren => write!(f, "parenthesis (round)"),
            Self::Bracket => write!(f, "bracket (square)"),
            Self::Brace => write!(f, "brace (curly)"),
        }
    }
}

/// Determines whether the given character is considered a Lisp delimiter.
///
/// Delimiters include all Unicode whitespace, round parentheses, square brackets, curly braces,
/// semicolons, single and double quotes, backticks, periods, and commas.
#[must_use = "this function is pure"]
pub const fn is_delimiter(character: char) -> bool {
    character.is_whitespace()
        || matches!(
            character,
            '(' | ')' | '[' | ']' | '{' | '}' | ';' | '"' | '\'' | '`' | '.' | ','
        )
}

#[must_use = "this function is pure"]
const fn escape_character(character: char) -> Option<char> {
    match character {
        '\\' | '"' => Some(character),
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        _ => None,
    }
}

/// An error that occurred during lexing.
#[derive(Error, Clone, PartialEq, Debug)]
#[non_exhaustive]
#[must_use = "this is an error type and shouldn't be ignored"]
pub enum LexError {
    /// The lexer was expecting more characters, but the input ended.
    #[error("Lex error: Input ended unexpectedly")]
    UnexpectedTermination,
    /// The lexer was expecting a certain type of character but got something else.
    #[error("Lex error: Invalid character {character} at index {index}")]
    InvalidChar {
        /// The index of the invalid character.
        index: usize,
        /// The invalid character.
        character: char,
    },
}

impl From<(usize, char)> for LexError {
    fn from((index, character): (usize, char)) -> Self {
        LexError::InvalidChar { index, character }
    }
}

impl From<Option<(usize, char)>> for LexError {
    fn from(value: Option<(usize, char)>) -> Self {
        value.map_or(LexError::UnexpectedTermination, Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_oks(cases: impl IntoIterator<Item = (&'static str, Vec<Token>)>) {
        for (string, tokens) in cases {
            let lexed_tokens: Result<Vec<_>, _> = Lexer::new(string.chars()).collect();
            assert_eq!(lexed_tokens, Ok(tokens));
        }
    }

    fn test_errs(cases: impl IntoIterator<Item = (&'static str, LexError)>) {
        for (string, error) in cases {
            let lexed_tokens: Result<Vec<_>, _> = Lexer::new(string.chars()).collect();
            assert_eq!(lexed_tokens, Err(error));
        }
    }

    #[test]
    fn lexes_parens() {
        test_oks([
            ("(", vec![tokens::LEFT_PAREN]),
            ("[", vec![tokens::LEFT_BRACKET]),
            ("{", vec![tokens::LEFT_BRACE]),
            (")", vec![tokens::RIGHT_PAREN]),
            ("]", vec![tokens::RIGHT_BRACKET]),
            ("}", vec![tokens::RIGHT_BRACE]),
        ]);
    }

    #[test]
    fn lexes_digits() {
        test_oks([
            ("0", vec![Token::Int(0)]),
            ("1", vec![Token::Int(1)]),
            ("2", vec![Token::Int(2)]),
            ("3", vec![Token::Int(3)]),
            ("4", vec![Token::Int(4)]),
            ("5", vec![Token::Int(5)]),
            ("6", vec![Token::Int(6)]),
            ("7", vec![Token::Int(7)]),
            ("8", vec![Token::Int(8)]),
            ("9", vec![Token::Int(9)]),
        ]);
    }

    #[test]
    fn lexes_multiple_digits() {
        test_oks([
            ("12", vec![Token::Int(12)]),
            ("123", vec![Token::Int(123)]),
            ("1234", vec![Token::Int(1234)]),
            ("12345", vec![Token::Int(12345)]),
        ]);
    }

    #[test]
    fn lexes_negatives() {
        test_oks([
            ("-0", vec![Token::Int(0)]),
            ("-1", vec![Token::Int(-1)]),
            ("-12", vec![Token::Int(-12)]),
            ("-123", vec![Token::Int(-123)]),
        ]);
    }

    #[test]
    fn requires_delimiter_after_int() {
        test_errs([
            (
                "1a",
                LexError::InvalidChar {
                    index: 1,
                    character: 'a',
                },
            ),
            (
                "12b",
                LexError::InvalidChar {
                    index: 2,
                    character: 'b',
                },
            ),
            (
                "3_",
                LexError::InvalidChar {
                    index: 1,
                    character: '_',
                },
            ),
            (
                "4-",
                LexError::InvalidChar {
                    index: 1,
                    character: '-',
                },
            ),
            (
                "5=",
                LexError::InvalidChar {
                    index: 1,
                    character: '=',
                },
            ),
        ]);
    }

    #[test]
    fn lexes_bools() {
        test_oks([("#t", vec![tokens::TRUE]), ("#f", vec![tokens::FALSE])]);
    }

    #[test]
    fn requires_fixed_pound_prefixes() {
        test_errs([
            ("#", LexError::UnexpectedTermination),
            (
                "#a",
                LexError::InvalidChar {
                    index: 1,
                    character: 'a',
                },
            ),
            (
                "# ",
                LexError::InvalidChar {
                    index: 1,
                    character: ' ',
                },
            ),
            (
                "#a",
                LexError::InvalidChar {
                    index: 1,
                    character: 'a',
                },
            ),
        ]);
    }

    #[test]
    fn lexes_strings() {
        test_oks([
            ("\"a\"", vec![Token::String("a".to_owned())]),
            ("\"ab\"", vec![Token::String("ab".to_owned())]),
            ("\" a b \"", vec![Token::String(" a b ".to_owned())]),
        ]);
    }

    #[test]
    fn requires_closed_strings() {
        test_errs([
            ("\"a", LexError::UnexpectedTermination),
            ("a\"bcd", LexError::UnexpectedTermination),
        ]);
    }

    #[test]
    fn lexes_escapes() {
        test_oks([
            ("\"a\\\\b\"", vec![Token::String("a\\b".to_owned())]),
            ("\"a\\\"b\"", vec![Token::String("a\"b".to_owned())]),
            ("\"a\\nb\"", vec![Token::String("a\nb".to_owned())]),
            ("\"a\\rb\"", vec![Token::String("a\rb".to_owned())]),
            ("\"a\\tb\"", vec![Token::String("a\tb".to_owned())]),
        ]);
    }

    #[test]
    fn requires_fixed_escapes() {
        test_errs([
            (
                "\"\\a\"",
                LexError::InvalidChar {
                    index: 2,
                    character: 'a',
                },
            ),
            (
                "\"\\ \"",
                LexError::InvalidChar {
                    index: 2,
                    character: ' ',
                },
            ),
            (
                "\"\\(\"",
                LexError::InvalidChar {
                    index: 2,
                    character: '(',
                },
            ),
        ]);
    }

    #[test]
    fn lexes_symbols() {
        test_oks([
            ("abc", vec![Token::Symbol("abc".to_owned())]),
            (" def ", vec![Token::Symbol("def".to_owned())]),
            ("-", vec![Token::Symbol("-".to_owned())]),
            ("-a", vec![Token::Symbol("-a".to_owned())]),
        ]);
    }

    #[test]
    fn strips_whitespace() {
        test_oks([(" \n\t\rasdf\r\t\n ", vec![Token::Symbol("asdf".to_owned())])]);
    }

    #[test]
    fn respects_delimiters() {
        test_oks([
            (
                "a(",
                vec![Token::Symbol("a".to_owned()), tokens::LEFT_PAREN],
            ),
            ("1(", vec![Token::Int(1), tokens::LEFT_PAREN]),
            ("#t(", vec![tokens::TRUE, tokens::LEFT_PAREN]),
        ]);
    }

    #[test]
    fn lexes_sample_program() {
        let program = "(define [double x])\n\t(map{lambda(k) (* 2 k)} x))\n(println \"doubled 2 3 4\")\n(println (double(list 2 3 4)))";
        test_oks([(
            program,
            vec![
                tokens::LEFT_PAREN,
                Token::Symbol("define".to_owned()),
                tokens::LEFT_BRACKET,
                Token::Symbol("double".to_owned()),
                Token::Symbol("x".to_owned()),
                tokens::RIGHT_BRACKET,
                tokens::RIGHT_PAREN,
                tokens::LEFT_PAREN,
                Token::Symbol("map".to_owned()),
                tokens::LEFT_BRACE,
                Token::Symbol("lambda".to_owned()),
                tokens::LEFT_PAREN,
                Token::Symbol("k".to_owned()),
                tokens::RIGHT_PAREN,
                tokens::LEFT_PAREN,
                Token::Symbol("*".to_owned()),
                Token::Int(2),
                Token::Symbol("k".to_owned()),
                tokens::RIGHT_PAREN,
                tokens::RIGHT_BRACE,
                Token::Symbol("x".to_owned()),
                tokens::RIGHT_PAREN,
                tokens::RIGHT_PAREN,
                tokens::LEFT_PAREN,
                Token::Symbol("println".to_owned()),
                Token::String("doubled 2 3 4".to_owned()),
                tokens::RIGHT_PAREN,
                tokens::LEFT_PAREN,
                Token::Symbol("println".to_owned()),
                tokens::LEFT_PAREN,
                Token::Symbol("double".to_owned()),
                tokens::LEFT_PAREN,
                Token::Symbol("list".to_owned()),
                Token::Int(2),
                Token::Int(3),
                Token::Int(4),
                tokens::RIGHT_PAREN,
                tokens::RIGHT_PAREN,
                tokens::RIGHT_PAREN,
            ],
        )]);
    }
}
