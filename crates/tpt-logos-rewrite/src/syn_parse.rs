//! Translation from `syn` expressions to [`MathLanguage`] e-graphs.
//!
//! This is what lets `#[logos::rewrite]` read ordinary Rust source:
//!
//! ```ignore
//! logos::assert_eq!(a * (b + c), (a * b) + (a * c));
//! ```
//!
//! becomes `(* a (+ b c))` and `(+ (* a b) (* a c))`.

use egg::{Id, RecExpr, Symbol};
use syn::{Expr, Lit, UnOp};

use crate::language::MathLanguage;

/// Parse a Rust expression into a `RecExpr`.
pub fn parse_expr(expr: &Expr) -> Result<RecExpr<MathLanguage>, String> {
    let mut rec = RecExpr::default();
    build(expr, &mut rec)?;
    Ok(rec)
}

/// Parse an egg s-expression, for tests and downstream rules.
pub fn parse_sexpr(text: &str) -> Result<RecExpr<MathLanguage>, String> {
    text.parse()
        .map_err(|error| format!("invalid s-expression `{text}`: {error}"))
}

fn build(expr: &Expr, rec: &mut RecExpr<MathLanguage>) -> Result<Id, String> {
    match expr {
        Expr::Paren(paren) => build(&paren.expr, rec),
        Expr::Group(group) => build(&group.expr, rec),
        Expr::Reference(reference) => build(&reference.expr, rec),
        Expr::Cast(cast) => build(&cast.expr, rec),
        Expr::Lit(lit) => build_lit(&lit.lit, expr, rec),
        Expr::Path(path) => {
            if path.qself.is_some() || path.path.segments.len() != 1 {
                return Err(format!(
                    "only single-segment variable names are supported in rewrite proofs: `{}`",
                    render(expr)
                ));
            }
            let name = path.path.segments[0].ident.to_string();
            Ok(rec.add(MathLanguage::Var(Symbol::from(name.as_str()))))
        }
        Expr::Unary(unary) => {
            if !matches!(unary.op, UnOp::Neg(_)) {
                return Err(format!(
                    "only unary `-` is supported in rewrite proofs: `{}`",
                    render(expr)
                ));
            }
            let inner = build(&unary.expr, rec)?;
            Ok(rec.add(MathLanguage::Neg([inner])))
        }
        Expr::Binary(binary) => {
            let lhs = build(&binary.left, rec)?;
            let rhs = build(&binary.right, rec)?;
            let node = match binary.op {
                syn::BinOp::Add(_) => MathLanguage::Add([lhs, rhs]),
                syn::BinOp::Sub(_) => MathLanguage::Sub([lhs, rhs]),
                syn::BinOp::Mul(_) => MathLanguage::Mul([lhs, rhs]),
                _ => {
                    return Err(format!(
                        "only `+`, `-` and `*` are supported in rewrite proofs: `{}`",
                        render(expr)
                    ))
                }
            };
            Ok(rec.add(node))
        }
        Expr::Call(call) => {
            let name = match call.func.as_ref() {
                Expr::Path(path) if path.path.segments.len() == 1 => {
                    path.path.segments[0].ident.to_string()
                }
                _ => {
                    return Err(format!(
                        "unsupported call in rewrite proof: `{}`",
                        render(expr)
                    ))
                }
            };
            let mut args = Vec::with_capacity(call.args.len());
            for arg in &call.args {
                args.push(build(arg, rec)?);
            }
            let node = match (name.as_str(), args.as_slice()) {
                ("min", [a, b]) => MathLanguage::Min([*a, *b]),
                ("max", [a, b]) => MathLanguage::Max([*a, *b]),
                _ => {
                    return Err(format!(
                        "unsupported function `{name}` in rewrite proof; supported: min/2, max/2"
                    ))
                }
            };
            Ok(rec.add(node))
        }
        Expr::MethodCall(method) => {
            if method.args.len() != 1 {
                return Err(format!(
                    "only two-operand matrix methods are supported: `{}`",
                    render(expr)
                ));
            }
            let lhs = build(&method.receiver, rec)?;
            let rhs = build(&method.args[0], rec)?;
            let node = match method.method.to_string().as_str() {
                "matadd" | "m_add" | "add_matrix" => MathLanguage::MAdd([lhs, rhs]),
                "matmul" | "m_mul" | "mul_matrix" => MathLanguage::MMul([lhs, rhs]),
                "min" => MathLanguage::Min([lhs, rhs]),
                "max" => MathLanguage::Max([lhs, rhs]),
                name => {
                    return Err(format!(
                        "unsupported method `.{name}()` in rewrite proof; supported: .matadd(), .matmul(), .min(), .max()"
                    ))
                }
            };
            Ok(rec.add(node))
        }
        Expr::Block(block) => {
            match block.block.stmts.as_slice() {
                [syn::Stmt::Expr(tail, None)] => build(tail, rec),
                _ => Err(format!(
                    "rewrite expressions must be a single expression, not a block: `{}`",
                    render(expr)
                )),
            }
        }
        _ => Err(format!(
            "unsupported syntax in rewrite proof: `{}` (supported: literals, variables, +, -, *, unary -, min, max, matrix methods)",
            render(expr)
        )),
    }
}

fn build_lit(lit: &Lit, expr: &Expr, rec: &mut RecExpr<MathLanguage>) -> Result<Id, String> {
    match lit {
        Lit::Int(int) => {
            let value = int
                .base10_parse::<i64>()
                .map_err(|error| format!("integer literal does not fit in i64: {error}"))?;
            Ok(rec.add(MathLanguage::Num(value)))
        }
        _ => Err(format!(
            "only integer literals are supported in rewrite proofs: `{}`",
            render(expr)
        )),
    }
}

fn render(expr: &Expr) -> String {
    use quote::ToTokens;
    expr.to_token_stream()
        .to_string()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    #[test]
    fn translates_distributivity() {
        let lhs = parse_expr(&parse_quote!(a * (b + c))).unwrap();
        let rhs = parse_expr(&parse_quote!((a * b) + (a * c))).unwrap();
        assert_eq!(lhs.to_string(), "(* a (+ b c))");
        assert_eq!(rhs.to_string(), "(+ (* a b) (* a c))");
    }

    #[test]
    fn translates_numeric_literals_and_negation() {
        let expr = parse_expr(&parse_quote!((2 * x) - -y)).unwrap();
        assert_eq!(expr.to_string(), "(- (* 2 x) (neg y))");
    }

    #[test]
    fn translates_matrix_methods() {
        let expr = parse_expr(&parse_quote!(a.matmul(b))).unwrap();
        assert_eq!(expr.to_string(), "(m* a b)");
    }

    #[test]
    fn rejects_division() {
        let error = parse_expr(&parse_quote!(a / b)).unwrap_err();
        assert!(error.contains("only `+`"));
    }
}
