use crate::lexer::{ParenType, Token};

use std::{
    collections::VecDeque,
    iter::{Enumerate, Peekable},
};
use thiserror::Error;

#[must_use = "parsers are lazy and do nothing unless consumed"]
pub struct Parser<I: Iterator> {
    tokens: Peekable<Enumerate<I>>,
}

impl<I: Iterator<Item = Token>> Parser<I> {
    pub fn new(tokens: impl IntoIterator<IntoIter = I>) -> Self {
        Self {
            tokens: tokens.into_iter().enumerate().peekable(),
        }
    }

    fn try_lex_s_expr(&mut self) -> Option<Result<ParsedSExpr, ParseError>> {
        Some(match self.tokens.next()? {
            (_, Token::LeftParen(left_paren_type)) => self.try_lex_list(left_paren_type),
            (index, Token::RightParen(paren_type)) => {
                Err(ParseError::UnopenedParen { index, paren_type })
            }
            (_, Token::Int(val)) => Ok(ParsedSExpr::Int(val)),
            (_, Token::Symbol(val)) => Ok(ParsedSExpr::Symbol(val)),
            (_, Token::Bool(val)) => Ok(ParsedSExpr::Bool(val)),
            (_, Token::String(val)) => Ok(ParsedSExpr::String(val)),
        })
    }

    fn try_lex_list(&mut self, left_paren_type: ParenType) -> Result<ParsedSExpr, ParseError> {
        let mut list = VecDeque::new();
        loop {
            match self.tokens.peek() {
                None => {
                    return Err(ParseError::UnclosedParen {
                        paren_type: left_paren_type,
                    });
                }
                Some(&(index, Token::RightParen(right_paren_type))) => {
                    self.tokens.next();
                    if left_paren_type == right_paren_type {
                        return Ok(ParsedSExpr::List(list));
                    }
                    return Err(ParseError::MismatchedParens {
                        index,
                        left_paren_type,
                        right_paren_type,
                    });
                }
                _ => {
                    let parsed_expr = self
                        .try_lex_s_expr()
                        .expect("the None branch above guarantees this is Some");
                    match parsed_expr {
                        Err(_) => return parsed_expr,
                        Ok(s_expr) => list.push_back(s_expr),
                    }
                }
            }
        }
    }
}

impl<I: Iterator<Item = Token>> Iterator for Parser<I> {
    type Item = Result<ParsedSExpr, ParseError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.try_lex_s_expr()
    }
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
pub enum ParsedSExpr {
    Int(i32),
    Symbol(String),
    Bool(bool),
    String(String),
    List(VecDeque<ParsedSExpr>),
}

#[derive(Error, Clone, PartialEq, Debug)]
#[non_exhaustive]
#[must_use = "this is an error type and shouldn't be ignored"]
pub enum ParseError {
    #[error("Parse error: Unclosed left parenthesis of type {paren_type}")]
    UnclosedParen { paren_type: ParenType },

    #[error("Parse error: Unopened right parenthesis of type {paren_type} at index {index}")]
    UnopenedParen { index: usize, paren_type: ParenType },

    #[error(
        "Parse error: Right-parenthesis type {right_paren_type} didn't match {left_paren_type} at index {index}"
    )]
    MismatchedParens {
        index: usize,
        left_paren_type: ParenType,
        right_paren_type: ParenType,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAREN_TYPES: [ParenType; 3] = [ParenType::Paren, ParenType::Bracket, ParenType::Brace];

    fn terminals() -> [(Token, ParsedSExpr); 6] {
        [
            (Token::Int(1), ParsedSExpr::Int(1)),
            (Token::Int(-1), ParsedSExpr::Int(-1)),
            (
                Token::Symbol("foo".to_owned()),
                ParsedSExpr::Symbol("foo".to_owned()),
            ),
            (Token::Bool(true), ParsedSExpr::Bool(true)),
            (Token::Bool(false), ParsedSExpr::Bool(false)),
            (
                Token::String("bar".to_owned()),
                ParsedSExpr::String("bar".to_owned()),
            ),
        ]
    }

    fn assert_parses_to(tokens: impl IntoIterator<Item = Token>, expected: Vec<ParsedSExpr>) {
        let parsed: Result<Vec<_>, _> = Parser::new(tokens).collect();
        assert_eq!(parsed, Ok(expected));
    }

    #[test]
    fn parses_terminals() {
        terminals()
            .into_iter()
            .for_each(|(token, s_expr)| assert_parses_to([token], vec![s_expr]));
    }

    #[test]
    fn parses_empty_lists() {
        for paren_type in PAREN_TYPES {
            let tokens = [Token::LeftParen(paren_type), Token::RightParen(paren_type)];
            assert_parses_to(tokens, vec![ParsedSExpr::List(VecDeque::new())]);
        }
    }

    #[test]
    fn parses_singleton_lists() {
        for paren_type in PAREN_TYPES {
            for (terminal, s_expr) in terminals() {
                let tokens = [
                    Token::LeftParen(paren_type),
                    terminal,
                    Token::RightParen(paren_type),
                ];
                let list_expr = ParsedSExpr::List(VecDeque::from([s_expr]));
                assert_parses_to(tokens, vec![list_expr]);
            }
        }
    }

    fn list_tokens(
        list_body: impl IntoIterator<Item = Token>,
        paren_type: ParenType,
    ) -> Vec<Token> {
        let mut tokens = vec![Token::LeftParen(paren_type)];
        tokens.extend(list_body);
        tokens.push(Token::RightParen(paren_type));
        tokens
    }

    #[test]
    fn parses_flat_lists() {
        let s_exprs = VecDeque::from(terminals().map(|(_, s_expr)| s_expr));
        let expected = vec![ParsedSExpr::List(s_exprs)];
        for paren_type in PAREN_TYPES {
            let tokens = list_tokens(terminals().map(|(token, _)| token), paren_type);
            assert_parses_to(tokens, expected.clone());
        }
    }

    #[test]
    fn parses_nested_lists() {
        let inner_token_lists = PAREN_TYPES
            .map(|paren_type| list_tokens(terminals().map(|(token, _)| token), paren_type));
        let body_tokens = inner_token_lists.into_iter().flatten();

        let inner_s_expr = ParsedSExpr::List(VecDeque::from(terminals().map(|(_, s_expr)| s_expr)));
        let outer_s_expr = ParsedSExpr::List(VecDeque::from([
            inner_s_expr.clone(),
            inner_s_expr.clone(),
            inner_s_expr.clone(),
        ]));
        let expected = vec![outer_s_expr];

        for paren_type in PAREN_TYPES {
            let tokens = list_tokens(body_tokens.clone(), paren_type);
            assert_parses_to(tokens, expected.clone());
        }
    }

    fn assert_rejects(tokens: impl IntoIterator<Item = Token>, error: ParseError) {
        let result: Result<Vec<_>, _> = Parser::new(tokens).collect();
        assert_eq!(result, Err(error));
    }

    #[test]
    fn rejects_single_left_paren() {
        for paren_type in PAREN_TYPES {
            assert_rejects(
                [Token::LeftParen(paren_type)],
                ParseError::UnclosedParen { paren_type },
            );
        }
    }

    #[test]
    fn rejects_single_right_paren() {
        for paren_type in PAREN_TYPES {
            assert_rejects(
                [Token::RightParen(paren_type)],
                ParseError::UnopenedParen {
                    index: 0,
                    paren_type: paren_type,
                },
            );
        }
    }

    #[test]
    fn rejects_mismatched_parens() {
        for left in PAREN_TYPES {
            for right in PAREN_TYPES {
                if left == right {
                    continue;
                }
                assert_rejects(
                    [Token::LeftParen(left), Token::RightParen(right)],
                    ParseError::MismatchedParens {
                        index: 1,
                        left_paren_type: left,
                        right_paren_type: right,
                    },
                );
            }
        }
    }
}
